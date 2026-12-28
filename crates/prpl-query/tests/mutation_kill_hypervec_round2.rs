//! Round-2 mutation-killing tests for `hypervec_analysis.rs`, `vector_embed.rs`,
//! `sqlite_store/vectors.rs`, and `sqlite_store/queries.rs`.
#![forbid(unsafe_code)]
#![cfg(not(target_arch = "wasm32"))]

use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_DEP, EDGE_IDX_EXT_DEP, EDGE_IDX_FILE, EDGE_IDX_FN,
    EDGE_IDX_SECURITY, HYPERVEC_DIM, VEC_KIND_FN_STRUCT,
};
use prpl_query::hypervec_analysis::{
    FuzzTraceRecord, compute_cut_impact, compute_temporal_drift, ingest_fuzz_trace, propagate_risk,
    rank_fuzz_targets, record_snapshot,
};
use prpl_query::vector_embed::{
    NodeVectorRecord, cosine_sq8, embed_function_struct, embed_mut_site, quantize_sq8,
};
use prpl_query::{QueryDb, SqliteHyperGraph};
use prpl_test_support::{TempWorkspace, minimal_manifest, minimal_workspace_manifest};
use sha2::{Digest, Sha256};

fn open_store(ws: &TempWorkspace) -> SqliteHyperGraph {
    SqliteHyperGraph::open(&ws.path().join("graph.sqlite")).expect("open sqlite hypergraph")
}

fn round4(v: f32) -> f32 {
    (v * 10_000.0).round() / 10_000.0
}

fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn make_unit_vec(idx: usize, val: i8) -> [i8; HYPERVEC_DIM] {
    let mut v = [0i8; HYPERVEC_DIM];
    v[idx % HYPERVEC_DIM] = val;
    v
}

fn make_vec_rec(key: &str, qvec: [i8; HYPERVEC_DIM], hash: &str) -> NodeVectorRecord {
    NodeVectorRecord {
        node_key: key.to_string(),
        vec_kind: VEC_KIND_FN_STRUCT.to_string(),
        qvec,
        body_t2_hash: hash.to_string(),
    }
}

#[test]
fn vector_embed_quantize_cosine_and_mut_site_boundaries() {
    let zeros = [0.0f32; HYPERVEC_DIM];
    assert_eq!(quantize_sq8(&zeros), [0i8; HYPERVEC_DIM]);

    let mut eps_vec = [0.0f32; HYPERVEC_DIM];
    eps_vec[0] = f32::EPSILON;
    assert_eq!(quantize_sq8(&eps_vec), [0i8; HYPERVEC_DIM]);

    let mut above_eps = [0.0f32; HYPERVEC_DIM];
    above_eps[0] = 1.0;
    let q_one = quantize_sq8(&above_eps);
    assert_eq!(q_one[0], 127);

    let q_zero = [0i8; HYPERVEC_DIM];
    assert!(approx_eq(cosine_sq8(&q_zero, &q_one), 0.0, 1e-6));
    assert!(approx_eq(cosine_sq8(&q_one, &q_zero), 0.0, 1e-6));
    assert!(approx_eq(cosine_sq8(&q_zero, &q_zero), 0.0, 1e-6));
    assert!(approx_eq(cosine_sq8(&q_one, &q_one), 1.0, 1e-5));

    let m_small = embed_mut_site("mut:a::1".into(), "cmp", "x == 1", 5);
    let m_mid = embed_mut_site("mut:a::2".into(), "cmp", "x == 1", 500);
    let m_cap = embed_mut_site("mut:a::3".into(), "cmp", "x == 1", 1000);
    let m_over = embed_mut_site("mut:a::4".into(), "cmp", "x == 1", 5000);
    assert_ne!(m_small.qvec, m_mid.qvec);
    assert_eq!(m_cap.qvec, m_over.qvec);
    assert_eq!(m_small.body_t2_hash, m_over.body_t2_hash);
}

#[test]
fn vector_embed_tokenizer_exact_digest_escapes_symbols_and_buckets() {
    let body = "if _var == 42 && \"a\\\"b\" != `c` || 'd' <= 9 >= 1 < 2 > 0 ! + - * / %";
    let (qvec, digest) = embed_function_struct(body, 3, 5, 2);

    let expected_tokens = [
        "if", "ID", "==", "NUM", "&&", "STR", "!=", "STR", "||", "STR", "<=", "NUM", ">=", "NUM",
        "<", "NUM", ">", "NUM", "!", "+", "-", "*", "/", "%",
    ];
    let mut h = Sha256::new();
    for tok in expected_tokens {
        h.update(tok.as_bytes());
        h.update(b"\x1f");
    }
    let expected_hex = format!("{:x}", h.finalize());
    assert_eq!(digest, expected_hex);

    // Unigram (0..32), bigram (32..48), and structural (48..60) buckets must all be positive.
    assert!(qvec[0..32].iter().any(|&v| v > 0));
    assert!(qvec[32..48].iter().any(|&v| v > 0));
    assert!(qvec[48] > 0, "control-flow bucket 48");
    assert!(qvec[53] > 0, "comparison bucket 53");
    assert!(qvec[54] > 0, "logical bucket 54");
    assert!(qvec[55] > 0, "arithmetic bucket 55");
    assert!(qvec[56] > 0, "NUM bucket 56");
    assert!(qvec[57] > 0, "STR bucket 57");
    assert!(qvec[58] > 0, "ID bucket 58");

    // Unterminated quote and trailing backslash inside quote must not panic or loop forever.
    let (_, d_unterm) = embed_function_struct("let x = \"unterminated", 1, 1, 0);
    let (_, d_trail) = embed_function_struct("let x = \"abc\\", 1, 1, 0);
    assert_eq!(d_unterm, d_trail);

    // Order of tokens changes bigram buckets (32..48) and FNV-1a unigram hashes distinguish keywords.
    let (v_ab, _) = embed_function_struct("if for return let", 1, 1, 0);
    let (v_ba, _) = embed_function_struct("let return for if", 1, 1, 0);
    assert_ne!(v_ab[32..48], v_ba[32..48]);
    let (v_if, _) = embed_function_struct("if", 1, 1, 0);
    let (v_for, _) = embed_function_struct("for", 1, 1, 0);
    assert_ne!(v_if[0..32], v_for[0..32]);
}

fn seed_propagate_graph(store: &SqliteHyperGraph) {
    store
        .record_edge(&[EDGE_IDX_FN, "file:a.rs", "fn:a.rs::clean"], 1, 0)
        .expect("fn clean");
    store
        .record_edge(&[EDGE_IDX_SECURITY, "file:a.rs", "fn:a.rs::sec"], 1, 0)
        .expect("sec");
    store
        .record_edge(&[EDGE_IDX_FN, "file:a.rs", "fn:a.rs::other"], 1, 0)
        .expect("fn other");
    store
        .record_edge(&[EDGE_IDX_FN, "file:solo.rs"], 1, 0)
        .expect("solo");
    store
        .record_edge(&[EDGE_IDX_C11_SINK, "file:b.rs", "fn:b.rs::sink"], 1, 0)
        .expect("sink");

    let traces = vec![
        FuzzTraceRecord {
            target: "fn:a.rs::sec".into(),
            status: "crash".into(),
            branch: "b1".into(),
            hits: 0,
        },
        FuzzTraceRecord {
            target: "fn:b.rs::sink".into(),
            status: "covered".into(),
            branch: "b2".into(),
            hits: 5,
        },
    ];
    assert_eq!(ingest_fuzz_trace(store, &traces).expect("ingest"), 2);
}

#[test]
fn hypervec_propagate_risk_exact_laplacian_steps_limits_and_fuzz_traces() {
    let ws = TempWorkspace::new("hv_propagate_exact");
    let store = open_store(&ws);
    assert!(
        propagate_risk(&store, 0.5, 2, 10)
            .expect("empty")
            .is_empty()
    );
    seed_propagate_graph(&store);

    let samples: Vec<i64> = store
        .conn()
        .prepare("SELECT e.samples FROM edges e JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0 JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'72756e3a66757a7a5f7472616365' ORDER BY e.samples ASC")
        .expect("prep")
        .query_map([], |r| r.get(0))
        .expect("q")
        .map(|r| r.expect("row"))
        .collect();
    assert_eq!(samples, vec![1, 5]);

    let r_zero = propagate_risk(&store, 0.5, 0, 20).expect("steps 0");
    let r_one = propagate_risk(&store, 0.5, 1, 20).expect("steps 1");
    let r_two = propagate_risk(&store, 0.5, 2, 20).expect("steps 2");
    assert_eq!(r_zero, r_one);
    assert_ne!(r_one, r_two);

    let b_row = r_one.iter().find(|r| r.node_key == "file:b.rs").expect("b");
    let sink_row = r_one
        .iter()
        .find(|r| r.node_key == "fn:b.rs::sink")
        .expect("sink");
    let sec_row = r_one
        .iter()
        .find(|r| r.node_key == "fn:a.rs::sec")
        .expect("sec");
    assert!(approx_eq(b_row.initial_risk, 0.8, 1e-4));
    assert!(approx_eq(b_row.diffused_risk, 0.6, 1e-4));
    assert!(!b_row.observed && sink_row.observed && sec_row.observed);
    assert!(approx_eq(sink_row.initial_risk, 0.0, 1e-4));
    assert!(approx_eq(sink_row.diffused_risk, 0.1414, 1e-3));
    assert!(approx_eq(sec_row.initial_risk, 1.0, 1e-4));

    for w in r_one.windows(2) {
        let ord = w[1]
            .diffused_risk
            .total_cmp(&w[0].diffused_risk)
            .then_with(|| w[0].node_key.cmp(&w[1].node_key));
        assert!(ord != std::cmp::Ordering::Greater);
    }
    assert_eq!(propagate_risk(&store, 0.5, 1, 2).expect("lim 2").len(), 2);
    assert_eq!(propagate_risk(&store, 0.5, 1, 0).expect("lim 0").len(), 1);
}

fn seed_rank_fuzz_store(store: &mut SqliteHyperGraph) {
    for edge in [
        [EDGE_IDX_SECURITY, "fn:hot", "file:x.rs"],
        [EDGE_IDX_FN, "file:x.rs", "fn:hot"],
        [EDGE_IDX_FN, "file:y.rs", "fn:obs"],
        [EDGE_IDX_FN, "file:z.rs", "fn:anom"],
        [EDGE_IDX_FN, "file:w.rs", "fn:base"],
        [EDGE_IDX_DEP, "file:x.rs", "file:y.rs"],
        [EDGE_IDX_DEP, "file:x.rs", "file:z.rs"],
    ] {
        store.record_edge(&edge, 1, 0).expect("seed edge");
    }
    ingest_fuzz_trace(
        store,
        &[FuzzTraceRecord {
            target: "fn:obs".into(),
            status: "covered".into(),
            branch: "b1".into(),
            hits: 3,
        }],
    )
    .expect("trace");
    let v_pos = make_unit_vec(0, 127);
    let v_neg = make_unit_vec(0, -127);
    store
        .flush_vectors(&[
            make_vec_rec("fn:hot", v_pos, "h1"),
            make_vec_rec("fn:obs", v_pos, "h2"),
            make_vec_rec("fn:base", v_pos, "h3"),
            make_vec_rec("fn:anom", v_neg, "h4"),
        ])
        .expect("flush");
}

#[test]
fn hypervec_rank_fuzz_targets_exact_formula_ordering_and_truncation() {
    let ws = TempWorkspace::new("hv_rank_fuzz");
    let mut store = open_store(&ws);
    assert!(
        rank_fuzz_targets(&store, 0.5, 1, 10)
            .expect("empty")
            .is_empty()
    );
    seed_rank_fuzz_store(&mut store);

    let ranked = rank_fuzz_targets(&store, 0.5, 1, 10).expect("rank");
    assert_eq!(ranked.len(), 4);
    assert!(!ranked[0].observed && !ranked[1].observed && !ranked[2].observed);
    assert!(ranked[3].observed && ranked[3].node_key == "fn:obs");

    for c in &ranked {
        let boost = if c.observed { 0.5 } else { 1.0 };
        let expected = round4(
            ((0.45 * c.diffused_risk + 0.30 * c.centrality + 0.25 * c.anomaly) * boost)
                .clamp(0.0, 1.0),
        );
        assert!(approx_eq(c.score, expected, 1e-3));
    }

    let anom = ranked
        .iter()
        .find(|c| c.node_key == "fn:anom")
        .expect("anom");
    let hot = ranked.iter().find(|c| c.node_key == "fn:hot").expect("hot");
    assert!(approx_eq(anom.anomaly, 1.0, 1e-3));
    assert!(approx_eq(hot.anomaly, 0.0, 1e-3));
    assert!(hot.centrality > anom.centrality && hot.diffused_risk > 0.5);
    assert_eq!(
        rank_fuzz_targets(&store, 0.5, 1, 2).expect("lim 2").len(),
        2
    );
    assert_eq!(
        rank_fuzz_targets(&store, 0.5, 1, 0).expect("lim 0").len(),
        1
    );
}

fn seed_temporal_snapshots(store: &mut SqliteHyperGraph) {
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:a", "crate:b"], 1, 0)
        .expect("ab");
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:b", "crate:c"], 1, 0)
        .expect("bc");
    store
        .flush_vectors(&[
            make_vec_rec("fn:same", make_unit_vec(0, 127), "s1"),
            make_vec_rec("fn:small", make_unit_vec(0, 127), "s2"),
            make_vec_rec("fn:big", make_unit_vec(0, 127), "s3"),
        ])
        .expect("v1");
    assert_eq!(record_snapshot(store, "s1").expect("s1"), (2, 3));

    let del_sql = "SELECT i1.edge_id FROM incidence i1 \
                   JOIN nodes n1 ON n1.id = i1.node_id AND i1.position = 1 \
                   AND n1.key = X'63726174653a62'";
    store
        .conn()
        .execute(
            &format!("DELETE FROM incidence WHERE edge_id IN ({del_sql})"),
            [],
        )
        .expect("del inc");
    store
        .conn()
        .execute(
            "DELETE FROM edges WHERE id NOT IN (SELECT edge_id FROM incidence)",
            [],
        )
        .expect("del edges");
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:c", "crate:d"], 1, 0)
        .expect("cd");
    let mut small_shifted = [0i8; HYPERVEC_DIM];
    small_shifted[0] = 100;
    small_shifted[1] = 78;
    store
        .flush_vectors(&[
            make_vec_rec("fn:same", make_unit_vec(0, 127), "s1"),
            make_vec_rec("fn:small", small_shifted, "s2b"),
            make_vec_rec("fn:big", make_unit_vec(0, -127), "s3b"),
        ])
        .expect("v2");
    assert_eq!(record_snapshot(store, "s2").expect("s2"), (2, 3));
}

#[test]
fn hypervec_temporal_drift_and_cut_impact_exact_metrics() {
    let ws = TempWorkspace::new("hv_drift_cut");
    let mut store = open_store(&ws);

    assert_eq!(record_snapshot(&store, "empty_a").expect("ea"), (0, 0));
    assert_eq!(record_snapshot(&store, "empty_b").expect("eb"), (0, 0));
    let empty_drift = compute_temporal_drift(&store, "empty_a", "empty_b", 5).expect("ed");
    assert_eq!(empty_drift.hed_raw, 0);
    assert!(approx_eq(empty_drift.hed_normalized, 0.0, 1e-6));

    seed_temporal_snapshots(&mut store);

    let drift = compute_temporal_drift(&store, "s1", "s2", 10).expect("drift");
    assert_eq!(
        (drift.added_edges, drift.deleted_edges, drift.hed_raw),
        (1, 1, 2)
    );
    assert!(approx_eq(drift.hed_normalized, round4(2.0 / 3.0), 1e-4));
    assert_eq!(drift.drifted_nodes.len(), 2);
    assert_eq!(drift.drifted_nodes[0].node_key, "fn:big");
    assert!(approx_eq(drift.drifted_nodes[0].cosine_drift, 2.0, 1e-4));
    assert_eq!(drift.drifted_nodes[1].node_key, "fn:small");
    assert!(drift.drifted_nodes[1].cosine_drift > 0.1);
    assert_eq!(
        compute_temporal_drift(&store, "s1", "s2", 1)
            .expect("d1")
            .drifted_nodes
            .len(),
        1
    );
    assert_eq!(
        compute_temporal_drift(&store, "s1", "s2", 0)
            .expect("d0")
            .drifted_nodes
            .len(),
        1
    );

    store
        .conn()
        .execute(
            "INSERT INTO graph_snapshots(snap_id, created_at, edges_json, vectors_json) \
             VALUES('bad_vec', 't', '[]', '{\"fn:short\":[1,2,3]}')",
            [],
        )
        .expect("bad vec");
    assert!(
        compute_temporal_drift(&store, "bad_vec", "bad_vec", 5)
            .expect("bad")
            .drifted_nodes
            .is_empty()
    );
}

#[test]
fn hypervec_cut_impact_empty_and_cyclic_chain() {
    let ws2 = TempWorkspace::new("hv_cut_only");
    let cut_store = open_store(&ws2);
    let empty_cut = compute_cut_impact(&cut_store, "crate:a").expect("empty cut");
    assert_eq!(empty_cut.baseline_reach, 0);
    assert!(approx_eq(empty_cut.sensitivity, 0.0, 1e-6));

    cut_store
        .record_edge(&[EDGE_IDX_DEP, "A", "B"], 1, 0)
        .expect("ab");
    cut_store
        .record_edge(&[EDGE_IDX_DEP, "B", "C"], 1, 0)
        .expect("bc");
    cut_store
        .record_edge(&[EDGE_IDX_DEP, "C", "D"], 1, 0)
        .expect("cd");
    cut_store
        .record_edge(&[EDGE_IDX_DEP, "C", "A"], 1, 0)
        .expect("ca");

    // Baseline reachable pairs: A->{B,C,D}(3), B->{C,D,A}(3), C->{D,A,B}(3), D->{}(0) => 9.
    // Cutting B: A->{}(0), C->{D,A}(2), D->{}(0) => 2. Delta = 7, sensitivity = round4(7/9)=0.7778.
    let cut = compute_cut_impact(&cut_store, "B").expect("cut B");
    assert_eq!(cut.baseline_reach, 9);
    assert_eq!(cut.post_cut_reach, 2);
    assert_eq!(cut.delta_reach, 7);
    assert!(approx_eq(cut.sensitivity, round4(7.0 / 9.0), 1e-4));
    assert_eq!(cut.affected_nodes, vec!["A", "C", "D"]);
}

#[test]
fn sqlite_vectors_type2_type3_supply_chain_and_triage_boundaries() {
    let ws = TempWorkspace::new("sqlite_vec_bounds");
    ws.write_file("Cargo.toml", &minimal_workspace_manifest(&["crates/demo"]));
    ws.write_file("crates/demo/Cargo.toml", &minimal_manifest("demo", "0.1.0"));
    let mut store = open_store(&ws);

    // Empty flush is a no-op.
    store.flush_vectors(&[]).expect("empty flush");
    assert_eq!(store.vector_count().expect("cnt"), 0);

    // Type-2 clones: 1 singleton (excluded), 1 pair, 1 triple with 64-char hashes.
    let h_single = "0".repeat(64);
    let h_pair = "a".repeat(64);
    let h_triple = "b".repeat(64);
    let mut recs = vec![
        make_vec_rec("fn:single", make_unit_vec(0, 127), &h_single),
        make_vec_rec("fn:p1", make_unit_vec(1, 127), &h_pair),
        make_vec_rec("fn:p2", make_unit_vec(1, 127), &h_pair),
        make_vec_rec("fn:t1", make_unit_vec(2, 127), &h_triple),
        make_vec_rec("fn:t2", make_unit_vec(2, 127), &h_triple),
        make_vec_rec("fn:t3", make_unit_vec(2, 127), &h_triple),
    ];
    // Add 6 near-duplicate Type-3 vectors with distinct hashes so >4 pairs match limit=1.
    for i in 0..6usize {
        let mut q = [0i8; HYPERVEC_DIM];
        q[10] = 120;
        q[11 + i] = 20;
        recs.push(make_vec_rec(
            &format!("fn:near{i}"),
            q,
            &format!("near_h_{i}"),
        ));
    }
    store.flush_vectors(&recs).expect("flush");

    let t2 = store.query_type2_clones(10).expect("t2");
    assert_eq!(t2.len(), 2);
    assert_eq!(t2[0].members.len(), 3);
    assert_eq!(t2[0].signature.len(), 16);
    assert_eq!(t2[1].members.len(), 2);
    assert_eq!(store.query_type2_clones(1).expect("t2 lim").len(), 1);

    // Type-3: identical hashes skipped, exact boundary sim == 1.0 included, sorted & truncated.
    recs.push(make_vec_rec("fn:exact_a", make_unit_vec(20, 127), "ex_h_a"));
    recs.push(make_vec_rec("fn:exact_b", make_unit_vec(20, 127), "ex_h_b"));
    store.flush_vectors(&recs).expect("flush2");

    let t3_all = store.query_type3_clones(0.95, 20).expect("t3 all");
    assert!(t3_all.len() >= 10);
    for cl in &t3_all {
        assert_ne!(cl.members[0], cl.members[1]);
        assert!(cl.similarity >= 0.95 && cl.similarity <= 1.0);
    }
    let t3_boundary = store.query_type3_clones(1.0, 1).expect("t3 bnd");
    assert_eq!(t3_boundary.len(), 1);
    assert!(approx_eq(t3_boundary[0].similarity, 1.0, 1e-4));
}

fn seed_supply_chain_and_triage(store: &mut SqliteHyperGraph) {
    let mut q1 = [0i8; HYPERVEC_DIM];
    q1[10] = 120;
    q1[11] = 20;
    let mut q2 = [0i8; HYPERVEC_DIM];
    q2[10] = 120;
    q2[12] = 20;
    store
        .flush_vectors(&[
            make_vec_rec("fn:near0", q1, "nh0"),
            make_vec_rec("fn:near1", q2, "nh1"),
        ])
        .expect("flush near");
    store
        .record_edge(&[EDGE_IDX_EXT_DEP, "ext:serde@1.0"], 1, 0)
        .expect("ext");
    for i in 0..17usize {
        let fkey = format!("file:runtime/c11/f{i:02}.c");
        let sinks = if i == 0 { 25 } else { 1 };
        for s in 0..sinks {
            store
                .record_edge(
                    &[EDGE_IDX_C11_SINK, &fkey, &format!("sink:malloc:{s}")],
                    1,
                    0,
                )
                .expect("sink");
        }
    }
    ingest_fuzz_trace(
        store,
        &[FuzzTraceRecord {
            target: "fn:crash_me".into(),
            status: "crash".into(),
            branch: "branch:b9".into(),
            hits: 2,
        }],
    )
    .expect("crash");
}

#[test]
fn sqlite_vectors_supply_chain_and_triage_exact_priorities() {
    let ws = TempWorkspace::new("sqlite_vec_triage");
    ws.write_file("Cargo.toml", &minimal_workspace_manifest(&["crates/demo"]));
    ws.write_file("crates/demo/Cargo.toml", &minimal_manifest("demo", "0.1.0"));
    let mut store = open_store(&ws);
    seed_supply_chain_and_triage(&mut store);

    let sc = store.query_supply_chain().expect("sc");
    assert_eq!(
        (sc.external_crates, sc.c11_sink_files, sc.c11_sink_edges),
        (1, 17, 41)
    );
    assert_eq!(sc.top_c11_files.len(), 15);
    assert_eq!(sc.top_c11_files[0], ("runtime/c11/f00.c".to_string(), 25));

    let triage = store
        .query_fail_closed_triage(ws.path(), "digest1", 50)
        .expect("triage");
    assert!(approx_eq(triage[0].priority, 3.2, 1e-3) && triage[0].rule == "fuzz_crash");
    assert!(
        triage
            .iter()
            .any(|e| e.source == "exact_gate" && approx_eq(e.priority, 3.0, 1e-3))
    );
    assert!(
        triage
            .iter()
            .any(|e| e.rule == "clone_candidate" && e.priority > 1.8)
    );
    let c11_entry = triage
        .iter()
        .find(|e| e.rule == "c11_sink_density" && e.subject == "runtime/c11/f00.c")
        .expect("c11 f00");
    assert!(approx_eq(c11_entry.priority, 1.5, 1e-3));
    for w in triage.windows(2) {
        assert!(w[0].priority >= w[1].priority);
    }
    assert_eq!(
        store
            .query_fail_closed_triage(ws.path(), "digest1", 3)
            .expect("lim")
            .len(),
        3
    );
}

#[test]
fn sqlite_queries_exact_closure_digests() {
    let ws = TempWorkspace::new("sqlite_queries_exact");
    ws.write_file("a.txt", "alpha");
    ws.write_file("sub/b.txt", "beta");
    ws.write_file("sub/.git/ignored.txt", "skip");
    ws.write_file("sub/target/ignored.txt", "skip");

    let got_paths = SqliteHyperGraph::paths_closure_digest(
        ws.path(),
        &["a.txt".to_string(), "sub".to_string()],
    )
    .expect("paths digest");
    let mut h = Sha256::new();
    for (rel, content) in [
        ("a.txt", b"alpha".as_slice()),
        ("sub/b.txt", b"beta".as_slice()),
    ] {
        let fsha = QueryDb::digest_bytes(content);
        h.update(rel.as_bytes());
        h.update(b":");
        h.update(fsha.as_bytes());
        h.update(b"\n");
    }
    assert_eq!(got_paths, format!("{:x}", h.finalize()));

    let store = open_store(&ws);
    store
        .record_edge(
            &[
                EDGE_IDX_FILE,
                "file:crates/k/src/lib.rs",
                "lang:rust",
                "crate:k",
                "file_sha:deadbeef",
                "loc_bucket:ok",
            ],
            1,
            0,
        )
        .expect("idx file");
    let got_crate = store.crate_closure_digest("k").expect("crate digest");
    let mut hc = Sha256::new();
    hc.update(b"crate:k\nfile:crates/k/src/lib.rs=file_sha:deadbeef");
    assert_eq!(got_crate, format!("{:x}", hc.finalize()));
    assert_eq!(
        store.crate_closure_digest("crate:k").expect("pref"),
        got_crate
    );
    assert!(compute_temporal_drift(&store, "no_such_a", "no_such_b", 5).is_err());
}

#[test]
fn sqlite_partial_drop_error_paths_kill_unwrap_try() {
    let ws = TempWorkspace::new("sqlite_drop_partial");
    let store = open_store(&ws);
    store
        .conn()
        .execute("DROP TABLE graph_snapshots", [])
        .expect("drop snaps");
    assert!(record_snapshot(&store, "s").is_err());
    assert!(compute_temporal_drift(&store, "s1", "s2", 5).is_err());

    store
        .conn()
        .execute("DROP TABLE node_vectors", [])
        .expect("drop vecs");
    assert!(rank_fuzz_targets(&store, 0.5, 1, 5).is_err());
    assert!(store.query_type2_clones(5).is_err());
    assert!(store.query_type3_clones(0.5, 5).is_err());
}

#[test]
fn sqlite_full_drop_error_paths_kill_unwrap_try() {
    let ws2 = TempWorkspace::new("sqlite_drop_all");
    let mut store2 = open_store(&ws2);
    for tbl in [
        "incidence",
        "node_vectors",
        "graph_snapshots",
        "edges",
        "nodes",
    ] {
        store2
            .conn()
            .execute(&format!("DROP TABLE {tbl}"), [])
            .expect("drop");
    }
    assert!(propagate_risk(&store2, 0.5, 1, 5).is_err());
    assert!(compute_cut_impact(&store2, "A").is_err());
    let trace = FuzzTraceRecord {
        target: "fn:a".into(),
        status: "crash".into(),
        branch: "b".into(),
        hits: 1,
    };
    assert!(ingest_fuzz_trace(&store2, &[trace]).is_err());
    assert!(
        store2
            .flush_vectors(&[make_vec_rec("fn:a", [0; HYPERVEC_DIM], "h")])
            .is_err()
    );
    assert!(store2.query_supply_chain().is_err());
    assert!(store2.query_fuzz_crashes().is_err());
    assert!(store2.stats().is_err());
    assert!(store2.indexed_file_shas().is_err());
    assert!(store2.query_affected(&["crate:k".into()]).is_err());
    assert!(store2.crate_closure_digest("k").is_err());
}
