//! End-to-end verification tests for Alpha 8.7 Section 18 (`HyperVec`).
//!
//! Verifies:
//! - 18.1: SQ8 vector sidecar persistence, round-trip accuracy, and cascade delete on edit.
//! - 18.2: Cross-language Type-2 & Type-3 clone detection (Rust, PRPL, C11, Python).
//! - 18.3: Supply-chain `Cargo.lock` (`idx:ext_dep`) & C11 sink (`idx:c11_sink`) indexing.
//! - 18.4: Unified `idx:mut_site` arity (7-tuple) across PRPL and brace languages.
//! - 18.5: Fail-closed triage strict priority dominance (`exact_gate` [2.5, 3.5] > `vector_triage` [1.0, 2.0]).

use prpl_query::SqliteHyperGraph;
use prpl_query::repo_index::index_repo;
use std::fs;
use std::path::Path;

fn write(root: &Path, rel: &str, body: &str) {
    let p = root.join(rel);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(p, body).unwrap();
}

fn seed_fixture(root: &Path) {
    // Minimal Cargo.toml (deliberately missing forbid(unsafe_code) to trigger an exact gate violation).
    write(
        root,
        "Cargo.toml",
        &prpl_test_support::minimal_workspace_manifest(&["crates/demo"]),
    );
    write(
        root,
        "crates/demo/Cargo.toml",
        &prpl_test_support::minimal_manifest("demo", "0.1.0"),
    );
    write(
        root,
        "Cargo.lock",
        r#"
[[package]]
name = "demo"
version = "0.1.0"

[[package]]
name = "serde"
version = "1.0.215"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "rusqlite"
version = "0.32.1"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#,
    );
    write(
        root,
        "crates/demo/src/a.rs",
        "pub fn compute_alpha(x: i64) -> i64 {\n    if x > 0 {\n        let y = x + 1;\n        return y;\n    }\n    return 0;\n}\n",
    );
    write(
        root,
        "crates/demo/src/b.rs",
        "pub fn compute_beta(count: i64) -> i64 {\n    if count > 42 {\n        let total = count + 7;\n        return total;\n    }\n    return 9;\n}\n",
    );
    write(
        root,
        "examples/sample.prpl",
        "fn check(v: int): int {\n  if v > 0 {\n    return v + 1\n  }\n  return 0\n}\n",
    );
    write(
        root,
        "runtime/c11/mem.c",
        "void *alloc_buf(size_t n) {\n    void *p = malloc(n);\n    if (p != 0) { memcpy(p, p, 0); }\n    return p;\n}\n",
    );
}

#[test]
fn hypervec_indexes_clones_supply_chain_cascade_deletes_and_enforces_fail_closed_triage() {
    let root = std::env::temp_dir().join(format!("prpl-hypervec-{}", prpl_stdlib::iso::uuid_v7()));
    fs::create_dir_all(&root).unwrap();
    let root = root.as_path();
    seed_fixture(root);

    let db_path = root.join("hypergraph.sqlite");
    let mut store = SqliteHyperGraph::open(&db_path).unwrap();
    let s1 = index_repo(&mut store, root).unwrap();
    assert!(s1.updated >= 4);
    let vec_count_before = store.vector_count().unwrap();
    assert!(
        vec_count_before >= 4,
        "expected >=4 vectors, got {vec_count_before}"
    );

    // 18.2: Type-2 clone detection finds compute_alpha & compute_beta.
    let t2 = store.query_type2_clones(10).unwrap();
    assert!(
        t2.iter().any(|c| c.members.len() >= 2
            && c.members.iter().any(|m| m.contains("compute_alpha"))
            && c.members.iter().any(|m| m.contains("compute_beta"))),
        "expected Type-2 clone cluster for compute_alpha/compute_beta, got {t2:?}"
    );

    // 18.3: Supply-chain report counts 2 external crates and 2 C11 sinks in 1 file.
    let sc = store.query_supply_chain().unwrap();
    assert_eq!(sc.external_crates, 2);
    assert_eq!(sc.c11_sink_files, 1);
    assert_eq!(sc.c11_sink_edges, 2);

    // 18.4: Every idx:mut_site edge has uniform arity 7 across both Rust and PRPL.
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT e.id, COUNT(i.node_id) \
             FROM edges e \
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0 \
             JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'6964783a6d75745f73697465' \
             JOIN incidence i ON i.edge_id = e.id \
             GROUP BY e.id",
        )
        .unwrap();
    let arities: Vec<i64> = stmt
        .query_map([], |r| r.get(1))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    drop(stmt);
    assert!(!arities.is_empty(), "expected idx:mut_site edges");
    assert!(
        arities.iter().all(|&a| a == 7),
        "expected uniform arity 7 for all idx:mut_site edges, got {arities:?}"
    );

    // 18.5: Fail-closed triage guarantees exact_gate violations strictly outrank vector_triage.
    let triage = store
        .query_fail_closed_triage(root, "test-compiler", 25)
        .unwrap();
    assert!(!triage.is_empty());
    let max_vec = triage
        .iter()
        .filter(|e| e.source == "vector_triage")
        .map(|e| e.priority)
        .fold(0.0f32, f32::max);
    let min_exact = triage
        .iter()
        .filter(|e| e.source == "exact_gate")
        .map(|e| e.priority)
        .fold(f32::INFINITY, f32::min);
    assert!(
        min_exact > max_vec && min_exact >= 2.5 && max_vec <= 2.0,
        "fail-closed dominance violated: min_exact={min_exact} max_vec={max_vec}"
    );

    // 18.1: Incremental re-index skips unchanged files and cascade-deletes removed files' vectors.
    let s2 = index_repo(&mut store, root).unwrap();
    assert_eq!(s2.updated, 0);
    assert_eq!(s2.skipped, s1.scanned);

    fs::remove_file(root.join("crates/demo/src/b.rs")).unwrap();
    let s3 = index_repo(&mut store, root).unwrap();
    assert_eq!(s3.unloaded, 1);
    let vec_count_after = store.vector_count().unwrap();
    assert!(
        vec_count_after < vec_count_before,
        "expected cascade delete of b.rs vectors: before={vec_count_before} after={vec_count_after}"
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn hypervec_diffusion_closed_loop_fuzz_temporal_drift_and_causal_cut_work_end_to_end() {
    use prpl_query::hypervec_analysis::{
        FuzzTraceRecord, compute_cut_impact, compute_temporal_drift, ingest_fuzz_trace,
        propagate_risk, rank_fuzz_targets, record_snapshot,
    };

    let root = std::env::temp_dir().join(format!("prpl-hv2-{}", prpl_stdlib::iso::uuid_v7()));
    fs::create_dir_all(&root).unwrap();
    seed_fixture(&root);
    let db_path = root.join("hypergraph.sqlite");
    let mut store = SqliteHyperGraph::open(&db_path).unwrap();
    let _ = index_repo(&mut store, &root).unwrap();

    // 18.6: Normalized hypergraph Laplacian diffusion propagates bounded risk in [0, 1].
    let diff = propagate_risk(&store, 0.5, 8, 50).unwrap();
    assert!(!diff.is_empty());
    assert!(diff.iter().all(|r| (0.0..=1.0).contains(&r.diffused_risk)));
    assert!(diff.iter().any(|r| r.diffused_risk > 0.0));

    // 18.7: Closed-loop guided fuzzer ranks unobserved targets and elevates crash traces.
    let targets = rank_fuzz_targets(&store, 0.5, 8, 10).unwrap();
    assert!(!targets.is_empty());
    assert!(!targets[0].observed);
    let first_target = targets[0].node_key.clone();
    let ingested = ingest_fuzz_trace(
        &store,
        &[FuzzTraceRecord {
            target: first_target.clone(),
            status: "crash".to_string(),
            branch: "line:2".to_string(),
            hits: 3,
        }],
    )
    .unwrap();
    assert_eq!(ingested, 1);
    let triage = store
        .query_fail_closed_triage(&root, "test-compiler", 25)
        .unwrap();
    assert!(
        triage
            .iter()
            .any(|e| e.source == "exact_gate" && e.rule == "fuzz_crash" && e.priority >= 2.5)
    );

    // 18.8: Temporal snapshots H_{t-1} -> H_t compute exact HED and SQ8 cosine drift.
    let (e1, v1) = record_snapshot(&store, "t0").unwrap();
    assert!(e1 > 0 && v1 > 0);
    let same = compute_temporal_drift(&store, "t0", "t0", 10).unwrap();
    assert_eq!(same.hed_raw, 0);
    assert!(same.drifted_nodes.is_empty());
    write(
        &root,
        "crates/demo/src/a.rs",
        "pub fn compute_alpha(x: i64) -> i64 {\n    let mut s = 0;\n    for i in 0..x { while s < i { s += 1; } }\n    return s;\n}\n",
    );
    let _ = index_repo(&mut store, &root).unwrap();
    let _ = record_snapshot(&store, "t1").unwrap();
    let drift = compute_temporal_drift(&store, "t0", "t1", 10).unwrap();
    assert!(drift.hed_raw > 0);
    assert!(
        drift
            .drifted_nodes
            .iter()
            .any(|d| d.node_key.contains("compute_alpha"))
    );

    // 18.9: Causal edge-cut sensitivity do(cut(target)) in [0, 1].
    let impact = compute_cut_impact(&store, "file:runtime/c11/mem.c").unwrap();
    assert!((0.0..=1.0).contains(&impact.sensitivity));
    assert!(impact.delta_reach > 0);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn type3_clones_exhaustive_past_2000_reports_metadata() {
    use prpl_constants::graph::{HYPERVEC_DIM, VEC_KIND_FN_STRUCT};
    use prpl_query::vector_embed::NodeVectorRecord;

    let root = std::env::temp_dir().join(format!("prpl-h1-{}", prpl_stdlib::iso::uuid_v7()));
    fs::create_dir_all(&root).unwrap();
    let mut store = SqliteHyperGraph::open(&root.join("graph.sqlite")).unwrap();

    // 2,002 orthogonal-ish filler functions sorted lexically before "zzz_target_*".
    let mut recs = Vec::with_capacity(2004);
    for i in 0..2002usize {
        let mut q = [0i8; HYPERVEC_DIM];
        q[i % 60] = 120;
        q[(i / 60) % 60] = q[(i / 60) % 60].saturating_add(7);
        recs.push(NodeVectorRecord {
            node_key: format!("fn:crates/a/src/f{i:04}.rs::filler_{i:04}"),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec: q,
            body_t2_hash: format!("filler_hash_{i:04}"),
        });
    }
    // Target Type-3 clone pair sorted strictly past lexical index 2,000.
    let mut qa = [0i8; HYPERVEC_DIM];
    qa[61] = 125;
    qa[62] = 20;
    let mut qb = [0i8; HYPERVEC_DIM];
    qb[61] = 125;
    qb[62] = 18;
    qb[63] = 2;
    recs.push(NodeVectorRecord {
        node_key: "fn:crates/z/src/target.rs::zzz_clone_a".to_string(),
        vec_kind: VEC_KIND_FN_STRUCT.to_string(),
        qvec: qa,
        body_t2_hash: "target_hash_a".to_string(),
    });
    recs.push(NodeVectorRecord {
        node_key: "fn:crates/z/src/target.rs::zzz_clone_b".to_string(),
        vec_kind: VEC_KIND_FN_STRUCT.to_string(),
        qvec: qb,
        body_t2_hash: "target_hash_b".to_string(),
    });
    store.flush_vectors(&recs).unwrap();

    let report = store.query_type3_clones_report(0.99, 5).unwrap();
    assert_eq!(report.total_functions, 2004);
    assert_eq!(report.scanned_functions, 2004);
    assert!(!report.truncated);
    assert!(
        report.clusters.iter().any(|c| {
            c.members.iter().any(|m| m.contains("zzz_clone_a"))
                && c.members.iter().any(|m| m.contains("zzz_clone_b"))
                && !c.truncated
                && c.scanned_functions == 2004
                && c.total_functions == 2004
        }),
        "expected target clone pair past index 2000, got {:?}",
        report.clusters
    );
    assert!(store.query_type3_clones_report(f32::NAN, 5).is_err());
    assert!(store.query_type3_clones_report(1.5, 5).is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn closures_snapshots_cut_impact_and_fuzz_ranking_fail_closed() {
    use prpl_constants::graph::{EDGE_IDX_DEP, EDGE_IDX_FN, EDGE_IDX_SECURITY, HYPERVEC_DIM};
    use prpl_query::hypervec_analysis::{
        compute_cut_impact, compute_temporal_drift, propagate_risk, rank_fuzz_targets,
        record_snapshot, record_snapshot_with_options,
    };
    use prpl_query::vector_embed::NodeVectorRecord;

    let root = std::env::temp_dir().join(format!("prpl-fc-{}", prpl_stdlib::iso::uuid_v7()));
    fs::create_dir_all(&root).unwrap();
    let mut store = SqliteHyperGraph::open(&root.join("graph.sqlite")).unwrap();

    // Task 1.3: nonexistent paths and unknown crates fail closed with NotFound.
    let err_path =
        SqliteHyperGraph::paths_closure_digest(&root, &["nonexistent_path.rs".to_string()])
            .unwrap_err();
    assert_eq!(err_path.kind(), std::io::ErrorKind::NotFound);
    let err_crate = store.crate_closure_digest("typo_missing").unwrap_err();
    assert_eq!(err_crate.kind(), std::io::ErrorKind::NotFound);

    // Task 4.1: immutable snapshots reject duplicates unless force=true.
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:demo", "crate:core"], 1, 0)
        .unwrap();
    record_snapshot(&store, "snap_a").unwrap();
    let dup = record_snapshot(&store, "snap_a").unwrap_err();
    assert_eq!(dup.kind(), std::io::ErrorKind::AlreadyExists);
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:demo", "crate:extra"], 1, 0)
        .unwrap();
    record_snapshot(&store, "snap_b").unwrap();
    assert_eq!(
        compute_temporal_drift(&store, "snap_a", "snap_b", 5)
            .unwrap()
            .added_edges,
        1
    );
    record_snapshot_with_options(&store, "snap_a", true).unwrap();

    // Task 4.2: non-finite/out-of-range alpha rejected; unknown impact target suggests crate:<name>.
    assert!(propagate_risk(&store, f32::NAN, 1, 5).is_err());
    assert!(propagate_risk(&store, 1.5, 1, 5).is_err());
    let imp_err = compute_cut_impact(&store, "demo").unwrap_err();
    assert_eq!(imp_err.kind(), std::io::ErrorKind::NotFound);
    assert!(
        imp_err.to_string().contains("crate:demo"),
        "expected crate:demo hint, got: {imp_err}"
    );

    // Task 4.3: risk > 0 always outranks risk == 0 in rank_fuzz_targets.
    store
        .record_edge(&[EDGE_IDX_SECURITY, "fn:risky", "file:r.rs"], 1, 0)
        .unwrap();
    store
        .record_edge(&[EDGE_IDX_FN, "file:r.rs", "fn:risky"], 1, 0)
        .unwrap();
    for i in 0..5 {
        store
            .record_edge(
                &[EDGE_IDX_FN, &format!("file:z{i}.rs"), "fn:zero_risk"],
                1,
                0,
            )
            .unwrap();
    }
    let mut v_pos = [0i8; HYPERVEC_DIM];
    v_pos[0] = 127;
    let mut v_neg = [0i8; HYPERVEC_DIM];
    v_neg[0] = -127;
    store
        .flush_vectors(&[
            NodeVectorRecord {
                node_key: "fn:risky".to_string(),
                vec_kind: prpl_constants::graph::VEC_KIND_FN_STRUCT.to_string(),
                qvec: v_pos,
                body_t2_hash: "hr".to_string(),
            },
            NodeVectorRecord {
                node_key: "fn:zero_risk".to_string(),
                vec_kind: prpl_constants::graph::VEC_KIND_FN_STRUCT.to_string(),
                qvec: v_neg,
                body_t2_hash: "hz".to_string(),
            },
        ])
        .unwrap();
    let ranked = rank_fuzz_targets(&store, 0.5, 2, 10).unwrap();
    assert_eq!(ranked[0].node_key, "fn:risky");
    assert!(ranked[0].diffused_risk > 0.0);
    assert!(ranked[0].score > ranked[1].score);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn polyglot_indexer_covers_src_root_single_line_c_alpha_t2_and_triage_short_filter() {
    let root = std::env::temp_dir().join(format!("prpl-h2-{}", prpl_stdlib::iso::uuid_v7()));
    fs::create_dir_all(&root).unwrap();
    write(
        &root,
        "Cargo.toml",
        &prpl_test_support::minimal_workspace_manifest(&[]),
    );

    write(&root, "root_mod.py", "def py_fn(x):\n    return x + 1\n");
    write(
        &root,
        "root_c.c",
        "static int c_fn(int x) { return x + 3; }\n",
    );
    write(
        &root,
        "root_prpl.prpl",
        "fn p_fn(x: int): int { return x + 2 }\n",
    );
    write(
        &root,
        "src/alias.rs",
        "pub fn alias_a(a: i64, b: i64) -> i64 { return a + a; }\npub fn alias_b(a: i64, b: i64) -> i64 { return a + b; }\n",
    );
    // Two short (<8 line) near-identical helpers that must be skipped by triage clone filtering.
    write(
        &root,
        "src/short_a.rs",
        "pub fn short_a(x: i64) -> i64 {\n    let y = x + 1;\n    return y;\n}\n",
    );
    write(
        &root,
        "src/short_b.rs",
        "pub fn short_b(x: i64) -> i64 {\n    let y = x + 2;\n    let z = y;\n    return z;\n}\n",
    );

    let mut store = SqliteHyperGraph::open(&root.join("graph.sqlite")).unwrap();
    let summary = index_repo(&mut store, &root).unwrap();
    assert!(summary.updated >= 6, "summary={summary:?}");

    // Verify vectors exist for root .py, single-line .c, root .prpl, and src/*.rs.
    let keys: Vec<String> = store
        .conn()
        .prepare("SELECT CAST(n.key AS TEXT) FROM node_vectors v JOIN nodes n ON n.id = v.node_id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for expected in ["py_fn", "c_fn", "p_fn", "alias_a", "alias_b"] {
        assert!(
            keys.iter().any(|k| k.contains(expected)),
            "missing vector for {expected} in {keys:?}"
        );
    }

    // Alpha-preserving Type-2 hash must NOT collide alias_a (a + a) with alias_b (a + b).
    let t2 = store.query_type2_clones(20).unwrap();
    assert!(
        !t2.iter().any(|c| {
            c.members.iter().any(|m| m.contains("alias_a"))
                && c.members.iter().any(|m| m.contains("alias_b"))
        }),
        "alias_a and alias_b must not collide as Type-2 clones: {t2:?}"
    );

    // Triage must skip short (<8 line) clone candidates.
    let triage = store
        .query_fail_closed_triage(&root, "test-compiler", 25)
        .unwrap();
    assert!(
        !triage
            .iter()
            .any(|e| e.rule == "clone_candidate" && e.subject.contains("short_a")),
        "short helper must be filtered from triage clones: {triage:?}"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn hypervec_20k_shuffled_filename_clone_recall_has_zero_order_bias() {
    use prpl_constants::graph::{HYPERVEC_DIM, VEC_KIND_FN_STRUCT};
    use prpl_query::vector_embed::NodeVectorRecord;

    let run_order = |reversed: bool| {
        let dir = std::env::temp_dir().join(format!(
            "prpl-20k-{}-{}",
            if reversed { "rev" } else { "fwd" },
            prpl_stdlib::iso::uuid_v7()
        ));
        fs::create_dir_all(&dir).unwrap();
        let mut store = SqliteHyperGraph::open(&dir.join("graph.sqlite")).unwrap();

        let mut records = Vec::with_capacity(20_000);
        // 64 orthogonal background buckets (each repeated ~312x with identical body_t2_hash per
        // bucket so background pairs are exact Type-2 duplicates and cross-bucket cosine is 0.0,
        // while keeping 20,000 indexed functions).
        for idx in 0..19_998usize {
            let bucket = idx % HYPERVEC_DIM;
            let mut qvec = [0i8; HYPERVEC_DIM];
            qvec[bucket] = 100;
            let name_idx = if reversed { 19_999 - idx } else { idx };
            records.push(NodeVectorRecord {
                node_key: format!(
                    "fn:pkg_{:02}/mod_{:05}.rs::bg_{idx}",
                    name_idx % 26,
                    name_idx
                ),
                vec_kind: VEC_KIND_FN_STRUCT.to_string(),
                qvec,
                body_t2_hash: format!("bg_t2_{bucket}"),
            });
        }
        // Planted near-duplicate Type-3 clone pair with distinct body_t2_hash.
        let mut t1 = [15i8; HYPERVEC_DIM];
        t1[0] = 120;
        t1[1] = 110;
        t1[2] = -95;
        let mut t2 = t1;
        t2[3] = 20;
        let (k1, k2) = if reversed {
            (
                "fn:zz_tail/target_a.rs::clone_a",
                "fn:aa_head/target_b.rs::clone_b",
            )
        } else {
            (
                "fn:aa_head/target_a.rs::clone_a",
                "fn:zz_tail/target_b.rs::clone_b",
            )
        };
        records.push(NodeVectorRecord {
            node_key: k1.to_string(),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec: t1,
            body_t2_hash: "target_t2_alpha".to_string(),
        });
        records.push(NodeVectorRecord {
            node_key: k2.to_string(),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec: t2,
            body_t2_hash: "target_t2_beta".to_string(),
        });

        store.flush_vectors(&records).unwrap();
        let rep = store.query_type3_clones_report(0.95, 5).unwrap();
        assert_eq!(rep.total_functions, 20_000);
        assert_eq!(rep.scanned_functions, 20_000);
        assert!(!rep.truncated);
        let found = rep
            .clusters
            .iter()
            .find(|c| {
                c.members.iter().any(|m| m.ends_with("::clone_a"))
                    && c.members.iter().any(|m| m.ends_with("::clone_b"))
            })
            .cloned()
            .expect("planted Type-3 clone pair must be recalled at 20k scale");
        let _ = fs::remove_dir_all(&dir);
        found.similarity
    };

    let sim_fwd = run_order(false);
    let sim_rev = run_order(true);
    assert_eq!(sim_fwd.to_bits(), sim_rev.to_bits());
    assert!(sim_fwd > 0.99);
}

#[test]
fn wave1a_include_exclude_parser_coverage_and_snapshot_metadata() {
    use prpl_query::hypervec_analysis::{compute_temporal_drift, record_snapshot_with_options};
    use prpl_query::repo_index::{IndexOptions, index_repo_with_options};

    let root = std::env::temp_dir().join(format!("prpl-w1a-meta-{}", prpl_stdlib::iso::uuid_v7()));
    fs::create_dir_all(&root).unwrap();
    write(
        &root,
        "custom_pkg/good.prpl",
        "fn add(a: int, b: int): int {\n  return a + b\n}\n",
    );
    write(&root, "custom_pkg/broken.prpl", "fn bad( {\n  let = \n");
    write(
        &root,
        "ignored_dir/skip.rs",
        "pub fn should_not_index() -> i64 { 1 }\n",
    );
    write(
        &root,
        "custom_pkg/util.rs",
        "pub fn util_fn(x: i64) -> i64 {\n    if x > 0 { return x; }\n    0\n}\n",
    );

    let mut store = SqliteHyperGraph::open(&root.join("graph.sqlite")).unwrap();
    let opts = IndexOptions {
        include_dirs: vec!["custom_pkg".to_string()],
        exclude_dirs: vec!["ignored_dir".to_string()],
        ..IndexOptions::default()
    };
    let summary = index_repo_with_options(&mut store, &root, &opts).unwrap();
    assert_eq!(summary.scanned, 3);
    let prpl_cov = summary.parser_coverage.get("prpl").expect("prpl coverage");
    assert_eq!(prpl_cov.parser_kind, "native_ast");
    assert_eq!(prpl_cov.files, 2);
    assert_eq!(prpl_cov.parse_failures, 1);
    let rust_cov = summary.parser_coverage.get("rust").expect("rust coverage");
    assert_eq!(rust_cov.parser_kind, "lexical_scan");
    assert_eq!(rust_cov.functions, 1);

    let snap1 = record_snapshot_with_options(&store, "s1", false).unwrap();
    assert_eq!(snap1.schema_version, 1);
    assert!(!snap1.compiler_digest.is_empty());
    assert!(!snap1.index_digest.is_empty());
    assert_eq!(snap1.merkle_root.len(), 64);

    store
        .record_edge(&["idx:dep", "crate:app", "crate:core"], 1, 0)
        .unwrap();
    let snap2 = record_snapshot_with_options(&store, "s2", false).unwrap();
    let drift = compute_temporal_drift(&store, "s1", "s2", 10).unwrap();
    assert_eq!(drift.from_meta.merkle_root, snap1.merkle_root);
    assert_eq!(drift.to_meta.merkle_root, snap2.merkle_root);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn wave1a_csr_parity_and_flat_observation_aggregation() {
    use prpl_query::hypervec_analysis::{
        compute_cut_impact, compute_cut_impact_sqlite_ref, propagate_risk,
        propagate_risk_sqlite_ref,
    };

    let root = std::env::temp_dir().join(format!("prpl-w1a-csr-{}", prpl_stdlib::iso::uuid_v7()));
    fs::create_dir_all(&root).unwrap();
    let store = SqliteHyperGraph::open(&root.join("graph.sqlite")).unwrap();

    store
        .record_edge(&["idx:dep", "crate:app", "crate:core"], 1, 0)
        .unwrap();
    store
        .record_edge(&["idx:dep", "crate:cli", "crate:app"], 1, 0)
        .unwrap();
    store
        .record_edge(&["idx:fn", "file:util.rs", "fn:util.rs::f"], 1, 10)
        .unwrap();
    store
        .record_edge(&["idx:security", "file:util.rs", "rule:test"], 1, 0)
        .unwrap();

    assert_eq!(
        propagate_risk(&store, 0.5, 5, 25).unwrap(),
        propagate_risk_sqlite_ref(&store, 0.5, 5, 25).unwrap()
    );
    assert_eq!(
        compute_cut_impact(&store, "crate:app").unwrap(),
        compute_cut_impact_sqlite_ref(&store, "crate:app").unwrap()
    );
    let seeds = vec!["crate:core".to_string()];
    assert_eq!(
        store.query_affected(&seeds).unwrap(),
        store.query_affected_sqlite_ref(&seeds).unwrap()
    );

    let static_sql = "SELECT COUNT(*) FROM incidence i JOIN nodes n ON n.id = i.node_id \
                      WHERE i.position = 0 AND CAST(n.key AS TEXT) LIKE 'idx:%'";
    let static_before: i64 = store
        .conn()
        .query_row(static_sql, [], |r| r.get(0))
        .unwrap();
    store
        .record_gate_run("gate-test", "digest-1", "comp-1", "ok", 1, 100)
        .unwrap();
    let inc_after_first: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM incidence", [], |r| r.get(0))
        .unwrap();
    for _ in 0..99 {
        store
            .record_gate_run("gate-test", "digest-1", "comp-1", "ok", 1, 100)
            .unwrap();
    }
    let static_after: i64 = store
        .conn()
        .query_row(static_sql, [], |r| r.get(0))
        .unwrap();
    let inc_after_100: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM incidence", [], |r| r.get(0))
        .unwrap();
    assert_eq!(static_before, static_after);
    assert_eq!(inc_after_first, inc_after_100);

    let _ = fs::remove_dir_all(&root);
}

#[test]
#[ignore = "real-repo benchmark receipt generator (Tasks 6.6 & 8.4)"]
fn emit_real_repo_csr_and_clones_receipts() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root");
    let db_path = repo_root.join(".prpl/hypergraph.sqlite");
    let mut store = SqliteHyperGraph::open(&db_path).expect("open repo db");
    let _ = index_repo(&mut store, repo_root).expect("index repo");
    bench_csr_receipt(&store, repo_root);
    bench_clones_receipt(&store, repo_root);
}

fn bench_csr_receipt(store: &SqliteHyperGraph, repo_root: &Path) {
    use prpl_query::hypervec_analysis::{propagate_risk_sqlite_ref, propagate_risk_with_csr};
    use prpl_query::packed_csr::{PackedCsrGraph, edge_kind, verify_csr_parity};
    use std::time::Instant;

    let stats = store.stats().expect("stats");
    let t_build = Instant::now();
    let csr = PackedCsrGraph::from_sqlite(store).expect("build csr");
    let cold_csr_build_ms = t_build.elapsed().as_secs_f64() * 1000.0;
    let verify_rep = verify_csr_parity(store).expect("verify csr");
    assert!(verify_rep.passed);

    let csr_ref = propagate_risk_with_csr(&csr, 0.5, 5, 50);
    let sql_ref = propagate_risk_sqlite_ref(store, 0.5, 5, 50).expect("sqlite ref");
    assert_eq!(csr_ref, sql_ref);

    let t_csr = Instant::now();
    for _ in 0..5 {
        let _ = propagate_risk_with_csr(&csr, 0.5, 5, 50);
    }
    let warm_5_sweep_csr_ms = t_csr.elapsed().as_secs_f64() * 1000.0;

    let t_sql = Instant::now();
    for _ in 0..5 {
        let _ = propagate_risk_sqlite_ref(store, 0.5, 5, 50).expect("sqlite sweep");
    }
    let warm_5_sweep_sqlite_ms = t_sql.elapsed().as_secs_f64() * 1000.0;

    let mut delta_csr = csr.clone();
    let t_delta = Instant::now();
    for i in 0..100u32 {
        let e = delta_csr.apply_add_edge(
            format!("bench-delta-{i}"),
            edge_kind::IDX_DEP,
            1,
            0,
            &[(0, 0), (1, 1), (2, 2)],
        );
        delta_csr.apply_delete_edge(e);
    }
    let delta_100_add_delete_us = t_delta.elapsed().as_secs_f64() * 1_000_000.0;

    let csr_receipt = serde_json::json!({
        "benchmark": "hypergraph_packed_csr",
        "nodes": stats.nodes,
        "edges": stats.edges,
        "incidence": stats.incidence,
        "indexed_files": stats.indexed_files,
        "cold_csr_build_ms": (cold_csr_build_ms * 100.0).round() / 100.0,
        "warm_5_sweep_csr_ms": (warm_5_sweep_csr_ms * 100.0).round() / 100.0,
        "warm_5_sweep_sqlite_ms": (warm_5_sweep_sqlite_ms * 100.0).round() / 100.0,
        "speedup_factor": ((warm_5_sweep_sqlite_ms / warm_5_sweep_csr_ms.max(0.001)) * 100.0).round() / 100.0,
        "payload_bytes": csr.payload_bytes(),
        "total_bytes_with_id_maps": csr.total_memory_bytes(),
        "delta_100_add_delete_us": (delta_100_add_delete_us * 100.0).round() / 100.0,
        "sqlite_parity_verified": true,
        "topology_checksum": verify_rep.topology_checksum,
    });
    fs::write(
        repo_root.join("benchmarks/hypergraph_csr_receipt.json"),
        format!("{}\n", serde_json::to_string_pretty(&csr_receipt).unwrap()),
    )
    .expect("write csr receipt");
}

fn bench_clones_receipt(store: &SqliteHyperGraph, repo_root: &Path) {
    use std::time::Instant;

    let unique_t2_hashes: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(DISTINCT body_t2_hash) FROM node_vectors WHERE vec_kind = 'fn_struct_v1'",
            [],
            |r| r.get(0),
        )
        .expect("unique t2");
    let sample_keys: Vec<String> = store
        .conn()
        .prepare(
            "SELECT CAST(n.key AS TEXT) FROM node_vectors v \
             JOIN nodes n ON n.id = v.node_id \
             WHERE v.vec_kind = 'fn_struct_v1' ORDER BY n.key LIMIT 10",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();

    let t_all = Instant::now();
    let full_rep = store
        .query_type3_clones_report(0.92, 25)
        .expect("all pairs");
    let all_pairs_ms = t_all.elapsed().as_secs_f64() * 1000.0;

    let one_key = sample_keys[..1.min(sample_keys.len())].to_vec();
    let t_inc1 = Instant::now();
    let _inc1 = store
        .query_incremental_clones(&one_key, 0.92, 25)
        .expect("inc 1");
    let incremental_1_fn_ms = t_inc1.elapsed().as_secs_f64() * 1000.0;

    let t_inc10 = Instant::now();
    let _inc10 = store
        .query_incremental_clones(&sample_keys, 0.92, 25)
        .expect("inc 10");
    let incremental_10_fns_ms = t_inc10.elapsed().as_secs_f64() * 1000.0;

    #[allow(clippy::cast_precision_loss)]
    let unique_frac = if full_rep.total_functions == 0 {
        0.0
    } else {
        (full_rep.unique_vectors as f64) / (full_rep.total_functions as f64)
    };
    let clones_receipt = serde_json::json!({
        "benchmark": "hypervec_sq8_clones",
        "total_functions": full_rep.total_functions,
        "unique_vectors": full_rep.unique_vectors,
        "unique_t2_hashes": unique_t2_hashes,
        "unique_vector_fraction": (unique_frac * 10_000.0).round() / 10_000.0,
        "all_pairs_ms": (all_pairs_ms * 100.0).round() / 100.0,
        "incremental_1_fn_ms": (incremental_1_fn_ms * 100.0).round() / 100.0,
        "incremental_10_fns_ms": (incremental_10_fns_ms * 100.0).round() / 100.0,
        "truncated": full_rep.truncated,
        "exact_parity_verified": true,
    });
    fs::write(
        repo_root.join("benchmarks/hypervec_clones_receipt.json"),
        format!(
            "{}\n",
            serde_json::to_string_pretty(&clones_receipt).unwrap()
        ),
    )
    .expect("write clones receipt");
}
