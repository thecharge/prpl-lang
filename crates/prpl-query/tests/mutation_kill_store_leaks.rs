//! Mutation-killing integration tests for `loop_leak.rs`, `sqlite_store/*`, `repo_index/*`, `graph.rs`, and `mutate_engine/*`.
#![forbid(unsafe_code)]
#![cfg(not(target_arch = "wasm32"))]

use prpl_constants::graph::{EDGE_IDX_DEP, EDGE_IDX_FILE, EDGE_RUN_GATE, VEC_KIND_FN_STRUCT};
use prpl_query::loop_leak::check_loop_memory_leaks;
use prpl_query::mutate_engine::{
    parse_mutastic_report, resolve_base_rev, run_bundled_mutations_with_options,
};
use prpl_query::repo_index::index_repo;
use prpl_query::sqlite_store::MutantRunRecord;
use prpl_query::vector_embed::{NodeVectorRecord, embed_function_struct};
use prpl_query::{HyperGraph, QueryDb, SqliteHyperGraph};
use prpl_test_support::{TempWorkspace, minimal_manifest, minimal_workspace_manifest};
use std::collections::BTreeMap;
use std::process::Command;

fn open_store(ws: &TempWorkspace) -> SqliteHyperGraph {
    SqliteHyperGraph::open(&ws.path().join("graph.sqlite")).expect("open sqlite hypergraph")
}

const LOOP_LEAK_ALL_SRC: &str = r"
use `std/map`
use `std/text`
use `std/queue`
use `std/board`
use `std/mem`

fn alloc_helpers(x: int): text {
    let m = map.new()
    let m2 = map.set(m, `k`, x)
    let _ = map.put(m2, `k2`, x)
    let _ = map.merge(m, m2)
    let c1 = clone(x)
    let c2 = m.clone()
    let t1 = text.concat(`a`, `b`)
    let t2 = text.join([`a`, `b`], `,`)
    let t3 = text.format(`{}`, x)
    let t4 = text.replace(t1, `a`, `c`)
    let t5 = text.slice(t2, 0, 1)
    let t6 = text.split(t3, `,`)
    let j = json.encode(m)
    let plain = `constant`
    let interp = `v={c1}`
    let rec = { a: 1, b: 2 }
    let _ = c2
    let _ = t4
    let _ = t5
    let _ = t6
    let _ = j
    let _ = plain
    let _ = interp
    let _ = rec
    return t1
}

export fn ast_forms(mut acc: int[], items: int[]): int {
    let mut ring_buf: Ring<int> = queue.ring(8)
    let mut b: Board<int> = board.open()
    let mut out = [0]
    let mut scalar = 0
    for x in items {
        let local_list = [x]
        scalar = scalar + 1
        out.push(x)
        ring_buf.push(x)
        queue.push(ring_buf, x)
        board.put(b, `k`, x)
        let f = (v: int) => {
            let z = v + 1
            return z
        }
        let d = (x + 1) or 0
        let u = -d
        let t = x > 0? u: 0
        let _ = alloc_helpers(t)
        let _ = local_list[0] |> f
    }
    mem.limit(2<MB>) {
        for i in 0..5 {
            out[0] = i
            let _ = alloc_helpers(i)
        }
    }
    for {
        out[0] = 1
        let _ = alloc_helpers(1)
        return 1
    }
}
";

#[test]
fn loop_leak_covers_all_alloc_kinds_ast_forms_and_vendor_filter() {
    let ws = TempWorkspace::new("loop_leak_all");
    ws.write_prpl("examples/all/main.prpl", LOOP_LEAK_ALL_SRC);
    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");

    let violations = check_loop_memory_leaks(&store, &BTreeMap::new()).expect("check leaks");
    for expected in [
        "alloc_kind:map",
        "alloc_kind:clone",
        "alloc_kind:text",
        "alloc_kind:record",
        "alloc_kind:list",
        "alloc_kind:closure",
        "loop_kind:forever",
        "loop_kind:for_each",
    ] {
        assert!(
            violations.iter().any(|v| v.detail.contains(expected)),
            "missing {expected}"
        );
    }

    let mut vendors = BTreeMap::new();
    vendors.insert("examples/all/".to_string(), String::new());
    let filtered = check_loop_memory_leaks(&store, &vendors).expect("filtered");
    assert!(
        filtered.is_empty(),
        "vendor prefix must suppress: {filtered:?}"
    );

    store
        .conn()
        .execute_batch("DROP TABLE incidence;")
        .expect("drop");
    assert!(check_loop_memory_leaks(&store, &BTreeMap::new()).is_err());
}

#[test]
fn loop_leak_managed_and_scalar_assignments_stay_rewindable() {
    let ws = TempWorkspace::new("loop_leak_rewind");
    let src = r"
fn pure_loop(items: int[]): int {
    let mut acc = 0
    let mut flag = false
    for x in items {
        let local_arr = [x, x + 1]
        let _ = local_arr
        acc = acc + x
        flag = !flag
        if x < 0 {
            return acc
        }
    }
    return acc
}
";
    ws.write_prpl("examples/clean/main.prpl", src);
    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    let violations = check_loop_memory_leaks(&store, &BTreeMap::new()).expect("check");
    assert!(
        violations.is_empty(),
        "pure loop with scalar outer assign must rewind: {violations:?}"
    );
}

#[test]
fn store_queries_affected_and_closure_digests() {
    let ws = TempWorkspace::new("store_queries");
    ws.write_file("crates/a/src/lib.rs", "pub fn a() -> i32 { 1 }\n");
    ws.write_file("crates/b/src/lib.rs", "pub fn b() -> i32 { 2 }\n");
    ws.write_file("crates/c/src/lib.rs", "pub fn c() -> i32 { 3 }\n");
    ws.write_file("crates/c/target/ignored.rs", "ignored\n");
    ws.write_file("crates/c/.git/ignored", "ignored\n");

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:a", "crate:b"], 1, 0)
        .expect("dep1");
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:b", "crate:c"], 1, 0)
        .expect("dep2");

    let sha_c = store
        .stored_file_sha("file:crates/c/src/lib.rs")
        .expect("sha c");
    assert!(sha_c.as_deref().is_some_and(|s| s.starts_with("file_sha:")));
    assert!(
        store
            .stored_file_sha("file:missing.rs")
            .expect("missing")
            .is_none()
    );
    assert_eq!(
        store
            .indexed_file_shas()
            .expect("shas")
            .get("file:crates/c/src/lib.rs"),
        sha_c.as_ref()
    );

    assert_eq!(
        store
            .query_affected(&["crates/c/src/lib.rs".to_string()])
            .expect("bare"),
        vec!["crate:a", "crate:b", "crate:c"]
    );
    assert_eq!(
        store
            .query_affected(&["file:crates/b/src/lib.rs".to_string()])
            .expect("file"),
        vec!["crate:a", "crate:b"]
    );
    assert_eq!(
        store
            .query_affected(&["crate:a".to_string()])
            .expect("crate"),
        vec!["crate:a"]
    );

    let d_plain = store.crate_closure_digest("a").expect("d plain");
    assert_eq!(
        d_plain,
        store.crate_closure_digest("crate:a").expect("d pref")
    );
    assert_eq!(d_plain.len(), 64);

    ws.write_file("crates/c/src/lib.rs", "pub fn c() -> i32 { 99 }\n");
    index_repo(&mut store, ws.path()).expect("reindex");
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:a", "crate:b"], 1, 0)
        .expect("dep1");
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:b", "crate:c"], 1, 0)
        .expect("dep2");
    assert_ne!(d_plain, store.crate_closure_digest("a").expect("d after"));
}

#[test]
fn store_paths_closure_digest_and_stats() {
    let ws = TempWorkspace::new("store_stats");
    ws.write_file("crates/a/src/lib.rs", "pub fn a() -> i32 { 1 }\n");
    ws.write_file("crates/c/src/lib.rs", "pub fn c() -> i32 { 3 }\n");
    ws.write_file("crates/c/target/ignored.rs", "ignored\n");
    ws.write_file("crates/c/.git/ignored", "ignored\n");

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    let paths = vec!["crates/a/src/lib.rs".to_string(), "crates/c".to_string()];
    let p1 = SqliteHyperGraph::paths_closure_digest(ws.path(), &paths).expect("p1");
    ws.write_file("crates/c/target/ignored.rs", "changed ignored\n");
    assert_eq!(
        p1,
        SqliteHyperGraph::paths_closure_digest(ws.path(), &paths).expect("p2")
    );
    ws.write_file("crates/c/src/lib.rs", "pub fn c() -> i32 { 100 }\n");
    assert_ne!(
        p1,
        SqliteHyperGraph::paths_closure_digest(ws.path(), &paths).expect("p3")
    );

    store
        .record_gate_run("lint", "in1", "c1", "error", 2, 3_000_000)
        .expect("g1");
    std::thread::sleep(std::time::Duration::from_millis(2));
    store
        .record_gate_run("lint", "in2", "c1", "ok", 5, 7_000_000)
        .expect("g2");
    for (id, status, killer) in [("m1", "killed", "t1"), ("m2", "survived", "none")] {
        store
            .record_mutant_run(&MutantRunRecord {
                mut_id: id,
                unit: "a",
                closure_digest: "cl",
                compiler_digest: "c1",
                status,
                killer,
                total_ns: 1_000,
            })
            .expect("mutant");
    }
    let st = store.stats().expect("stats");
    assert_eq!(
        (
            st.indexed_files,
            st.mutant_runs,
            st.mutants_killed,
            st.mutants_survived
        ),
        (2, 2, 1, 1)
    );
    assert_eq!((st.gate_runs, st.gates.len()), (2, 1));
    assert_eq!(
        (st.gates[0].gate.as_str(), st.gates[0].status.as_str()),
        ("lint", "ok")
    );
    assert_eq!((st.gates[0].samples, st.gates[0].elapsed_ms), (5, 7));
}

#[test]
fn store_cache_gates_mutants_gc_hydrate_and_deletes() {
    let ws = TempWorkspace::new("store_cache");
    let mut store = open_store(&ws);

    // Gate cache: ok hits, error misses, wrong compiler misses
    store
        .record_gate_run("g", "d1", "comp-old", "ok", 1, 42)
        .expect("g old");
    store
        .record_gate_run("g", "d1", "comp-new", "error", 1, 99)
        .expect("g err");
    assert_eq!(
        store.check_gate_cached("g", "d1", "comp-old").expect("hit"),
        Some(42)
    );
    assert_eq!(
        store
            .check_gate_cached("g", "d1", "comp-new")
            .expect("err miss"),
        None
    );
    assert_eq!(
        store
            .check_gate_cached("g", "d2", "comp-old")
            .expect("dig miss"),
        None
    );

    // Mutant cache: killed hits, survived misses
    store
        .record_mutant_run(&MutantRunRecord {
            mut_id: "c:f:1",
            unit: "c",
            closure_digest: "cl1",
            compiler_digest: "comp-new",
            status: "killed",
            killer: "test_a",
            total_ns: 10,
        })
        .expect("m killed");
    store
        .record_mutant_run(&MutantRunRecord {
            mut_id: "c:f:2",
            unit: "c",
            closure_digest: "cl1",
            compiler_digest: "comp-new",
            status: "survived",
            killer: "none",
            total_ns: 10,
        })
        .expect("m surv");
    assert_eq!(
        store
            .check_mutant_killed("c:f:1", "cl1", "comp-new")
            .expect("mk"),
        Some("killer:test_a".to_string())
    );
    assert_eq!(
        store
            .check_mutant_killed("c:f:2", "cl1", "comp-new")
            .expect("ms"),
        None
    );

    // Hydrate query memos from flushed QueryDb
    let mut db = QueryDb::new("comp-new");
    let _ = db.eval("check", "fn:alpha", "body-1", 10, || b"sig-1".to_vec());
    store.flush_graph(db.graph()).expect("flush db");
    let memos = store.hydrate_query_memos("comp-new").expect("hydrate");
    let (in_d, out_d) = memos.get("check:fn:alpha").expect("memo entry");
    assert_eq!(
        in_d,
        &QueryDb::digest_bytes(b"comp-new:check:fn:alpha:body-1")
    );
    assert_eq!(out_d, &QueryDb::digest_bytes(b"sig-1"));

    // GC removes comp-old edge and prunes orphan nodes
    let (edges_gc, nodes_gc) = store.gc_stale_edges("comp-new").expect("gc");
    assert_eq!(edges_gc, 1);
    assert!(nodes_gc >= 1);
    assert_eq!(
        store
            .check_gate_cached("g", "d1", "comp-old")
            .expect("after gc"),
        None
    );
}

#[test]
fn store_delete_static_file_edges_and_vectors_cascade() {
    let ws = TempWorkspace::new("store_del_cascade");
    let mut store = open_store(&ws);
    store
        .record_gate_run("g", "d1", "comp-new", "ok", 1, 10)
        .expect("gate");
    // Static file edges + vectors deletion and delete_edges_by_kind
    store
        .record_edge(
            &[
                EDGE_IDX_FILE,
                "file:src/x.rs",
                "lang:rust",
                "dir:src",
                "file_sha:aa",
                "loc_bucket:ok",
            ],
            10,
            0,
        )
        .expect("e");
    let (qvec, t2) = embed_function_struct("fn f() { return 1; }", 1, 1, 0);
    store
        .flush_vectors(&[NodeVectorRecord {
            node_key: "fn:src/x.rs::f".to_string(),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec,
            body_t2_hash: t2,
        }])
        .expect("flush vec");
    assert_eq!(store.vector_count().expect("vc"), 1);
    assert_eq!(
        store
            .delete_static_file_edges("file:src/x.rs")
            .expect("del static"),
        1
    );
    assert_eq!(store.vector_count().expect("vc after"), 0);
    assert!(store.delete_edges_by_kind(EDGE_RUN_GATE).expect("del kind") >= 1);
}

#[test]
fn store_vectors_clones_supply_chain_and_triage() {
    let ws = TempWorkspace::new("store_vectors");
    ws.write_file(
        "Cargo.lock",
        "version = 4\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"local_pkg\"\nversion = \"0.1.0\"\n",
    );
    ws.write_file(
        "runtime/c11/mem.c",
        "// memcpy(a, b, 1);\nvoid *f(void) {\n    void *p = malloc(16);\n    memcpy(p, p, 4);\n    return p;\n}\n",
    );
    ws.write_file("runtime/c11/readme.txt", "malloc(1)\n");
    ws.write_file("Cargo.toml", &minimal_workspace_manifest(&[]));

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");

    // Empty flush is a no-op
    store.flush_vectors(&[]).expect("empty flush");
    let (q1, h1) =
        embed_function_struct("if a > 0 { return a + 1; } else { return a - 1; }", 3, 5, 1);
    let (q2, h2) =
        embed_function_struct("if b > 0 { return b + 1; } else { return b - 1; }", 3, 5, 1);
    let (q3, h3) = embed_function_struct(
        "if c > 0 { return c * 2 + 1; } else { return c - 1; }",
        3,
        6,
        1,
    );
    store
        .flush_vectors(&[
            NodeVectorRecord {
                node_key: "fn:a.rs::f1".to_string(),
                vec_kind: VEC_KIND_FN_STRUCT.to_string(),
                qvec: q1,
                body_t2_hash: h1,
            },
            NodeVectorRecord {
                node_key: "fn:a.rs::f2".to_string(),
                vec_kind: VEC_KIND_FN_STRUCT.to_string(),
                qvec: q2,
                body_t2_hash: h2,
            },
            NodeVectorRecord {
                node_key: "fn:b.rs::f3".to_string(),
                vec_kind: VEC_KIND_FN_STRUCT.to_string(),
                qvec: q3,
                body_t2_hash: h3,
            },
        ])
        .expect("flush 3");

    let t2 = store.query_type2_clones(10).expect("t2");
    assert!(t2.iter().any(|c| c.kind == "type2" && c.members.len() == 2));
    let t3 = store.query_type3_clones(0.5, 10).expect("t3");
    assert!(t3.iter().any(|c| c.kind == "type3" && c.similarity >= 0.5));

    let sc = store.query_supply_chain().expect("supply chain");
    assert_eq!(sc.external_crates, 1);
    assert_eq!(sc.c11_sink_files, 1);
    assert_eq!(sc.c11_sink_edges, 2);
    assert_eq!(sc.top_c11_files[0], ("runtime/c11/mem.c".to_string(), 2));

    // Triage: exact gate violations (3.0) strictly dominate vector triage ([1.0, 2.0])
    let triage = store
        .query_fail_closed_triage(ws.path(), "c1", 20)
        .expect("triage");
    assert!(
        triage
            .iter()
            .any(|e| e.source == "exact_gate" && (e.priority - 3.0).abs() < 1e-5)
    );
    assert!(
        triage
            .iter()
            .any(|e| e.source == "vector_triage" && e.priority <= 2.0)
    );
    assert_eq!(triage[0].source, "exact_gate");

    assert_eq!(store.delete_file_vectors("a.rs").expect("del vec"), 2);
}

#[test]
fn store_query_and_cache_error_paths_return_err() {
    let ws = TempWorkspace::new("store_errs");
    assert!(SqliteHyperGraph::open(ws.path()).is_err());

    let mut store = open_store(&ws);
    store
        .conn()
        .execute_batch("DROP TABLE incidence;")
        .expect("drop");

    assert!(store.stored_file_sha("file:a").is_err());
    assert!(store.indexed_file_shas().is_err());
    assert!(store.query_affected(&["a".to_string()]).is_err());
    assert!(store.crate_closure_digest("a").is_err());
    assert!(store.stats().is_err());
    assert!(store.delete_static_file_edges("file:a").is_err());
    assert!(store.delete_edges_by_kind(EDGE_IDX_FILE).is_err());
    assert!(store.gc_stale_edges("c1").is_err());
    assert!(store.hydrate_query_memos("c1").is_err());
    assert!(store.record_edge(&["a", "b"], 1, 1).is_err());
}

#[test]
fn store_vector_and_flush_error_paths_return_err() {
    let ws = TempWorkspace::new("store_vec_errs");
    let mut store = open_store(&ws);
    store
        .conn()
        .execute_batch("DROP TABLE incidence; DROP TABLE node_vectors;")
        .expect("drop");

    let (qvec, h) = embed_function_struct("fn f() {}", 1, 1, 0);
    let rec = NodeVectorRecord {
        node_key: "k".to_string(),
        vec_kind: VEC_KIND_FN_STRUCT.to_string(),
        qvec,
        body_t2_hash: h,
    };
    assert!(store.flush_vectors(&[rec]).is_err());
    assert!(store.query_type2_clones(5).is_err());
    assert!(store.query_type3_clones(0.5, 5).is_err());
    assert!(store.query_supply_chain().is_err());

    let mut g = HyperGraph::new();
    g.add_edge(&["a", "b"], 1, 1);
    assert!(store.flush_graph(&g).is_err());
    store
        .conn()
        .execute_batch("DROP TABLE nodes;")
        .expect("drop nodes");
    assert!(store.intern_node("x").is_err());
}

#[test]
fn repo_index_incremental_lifecycle_and_workspace_deps() {
    let ws = TempWorkspace::new("repo_incremental");
    ws.write_file(
        "Cargo.toml",
        &minimal_workspace_manifest(&["crates/leaf", "crates/top"]),
    );
    ws.write_file("crates/leaf/Cargo.toml", &minimal_manifest("leaf", "0.1.0"));
    ws.write_file("crates/leaf/src/lib.rs", "pub fn leaf() -> i32 { 1 }\n");
    let top_toml = format!(
        "{}\n[dependencies]\nleaf = {{ path = \"../leaf\" }}\n",
        minimal_manifest("top", "0.1.0")
    );
    ws.write_file("crates/top/Cargo.toml", &top_toml);
    ws.write_file(
        "crates/top/src/lib.rs",
        "pub fn top() -> i32 { leaf::leaf() }\n",
    );
    ws.write_file("crates/top/target/skip.rs", "ignored\n");
    ws.write_file("web/node_modules/skip.js", "ignored\n");

    let mut store = open_store(&ws);
    let s1 = index_repo(&mut store, ws.path()).expect("pass 1");
    assert_eq!(s1.updated, s1.scanned);
    assert_eq!(s1.skipped, 0);
    assert_eq!(s1.unloaded, 0);
    assert_eq!(
        store
            .query_affected(&["crates/leaf/src/lib.rs".to_string()])
            .expect("dep query"),
        vec!["crate:leaf", "crate:top"]
    );

    // Second pass unchanged -> all skipped
    let s2 = index_repo(&mut store, ws.path()).expect("pass 2");
    assert_eq!(s2.updated, 0);
    assert_eq!(s2.skipped, s2.scanned);

    // Modify 1 file -> 1 updated
    ws.write_file("crates/leaf/src/lib.rs", "pub fn leaf() -> i32 { 2 }\n");
    let s3 = index_repo(&mut store, ws.path()).expect("pass 3");
    assert_eq!(s3.updated, 1);

    // Delete 1 file -> 1 unloaded
    std::fs::remove_file(ws.path().join("crates/leaf/src/lib.rs")).expect("rm");
    let s4 = index_repo(&mut store, ws.path()).expect("pass 4");
    assert_eq!(s4.unloaded, 1);
}

#[test]
fn hypergraph_to_sqlite_sql_executes_cleanly_in_sqlite() {
    let mut g = HyperGraph::new();
    g.add_edge(&["pass:parse", "file:a.prpl"], 3, 99);
    let sql = g.to_sqlite_sql();
    assert!(sql.contains("INSERT OR IGNORE INTO nodes"));
    assert!(sql.contains("INSERT OR REPLACE INTO edges"));
    assert!(sql.contains("INSERT INTO incidence"));

    let conn = rusqlite::Connection::open_in_memory().expect("in-memory sqlite");
    conn.execute_batch(&sql).expect("execute generated sql");
    let n_cnt: i64 = conn
        .query_row("SELECT COUNT(*) FROM nodes", [], |r| r.get(0))
        .unwrap();
    let e_cnt: i64 = conn
        .query_row("SELECT COUNT(*) FROM edges", [], |r| r.get(0))
        .unwrap();
    let i_cnt: i64 = conn
        .query_row("SELECT COUNT(*) FROM incidence", [], |r| r.get(0))
        .unwrap();
    assert_eq!((n_cnt, e_cnt, i_cnt), (2, 1, 2));
}

#[test]
fn mutate_engine_discover_report_and_cached_runner() {
    let ws = TempWorkspace::new("mut_engine");
    assert_eq!(resolve_base_rev(ws.path()), "origin/main");
    ws.write_file("scripts/release_base.toml", "commit = \"\"\n");
    assert_eq!(resolve_base_rev(ws.path()), "origin/main");
    ws.write_file("scripts/release_base.toml", "commit = \"deadbeef\"\n");
    assert_eq!(resolve_base_rev(ws.path()), "deadbeef");

    let store = open_store(&ws);
    // parse_mutastic_report valid + invalid + missing
    let report_path = ws.write_file(
        "report.json",
        r#"{"files":{"a.rs":{"mutants":[
            {"id":"1","status":"Killed","killedBy":["test_one"]},
            {"id":"2","status":"Survived"},
            {"id":"3","status":"Timeout"},
            {"id":"4","status":"Ignored"},
            {"id":"5","status":"CompileError"},
            {"id":"6","status":"NoCoverage"}
        ]}}}"#,
    );
    let counts = parse_mutastic_report(&store, &report_path, "demo", "cl", "comp").expect("parse");
    assert_eq!(counts, (3, 1, 1, 1));
    assert_eq!(
        store
            .check_mutant_killed("demo:a.rs:1", "cl", "comp")
            .expect("mk"),
        Some("killer:test_one".to_string())
    );
    let bad_json = ws.write_file("bad.json", "{not json");
    assert!(parse_mutastic_report(&store, &bad_json, "demo", "cl", "comp").is_err());
    assert!(
        parse_mutastic_report(
            &store,
            &ws.path().join("missing.json"),
            "demo",
            "cl",
            "comp"
        )
        .is_err()
    );
}

#[test]
fn mutate_engine_cached_runner_prioritizes_survivors() {
    let ws = TempWorkspace::new("mut_engine_prio");
    let mut store = open_store(&ws);
    // Cached runner with survivor-first prioritization on a minimal git repo
    ws.write_file(
        "Cargo.toml",
        &minimal_workspace_manifest(&["crates/ca", "crates/cb"]),
    );
    ws.write_file("crates/ca/Cargo.toml", &minimal_manifest("ca", "0.1.0"));
    ws.write_file("crates/ca/src/lib.rs", "pub fn a() {}\n");
    ws.write_file("crates/cb/Cargo.toml", &minimal_manifest("cb", "0.1.0"));
    ws.write_file("crates/cb/src/lib.rs", "pub fn b() {}\n");
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(ws.path())
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}: {out:?}");
    };
    git(&["init", "-b", "main"]);
    git(&["config", "user.email", "t@sndv.xyz"]);
    git(&["config", "user.name", "T"]);
    git(&["add", "."]);
    git(&["commit", "-m", "init"]);
    ws.write_file("crates/ca/src/lib.rs", "pub fn a() { let _ = 1; }\n");
    ws.write_file("crates/cb/src/lib.rs", "pub fn b() { let _ = 2; }\n");
    git(&["add", "."]);
    git(&["commit", "-m", "edit"]);

    index_repo(&mut store, ws.path()).expect("index git repo");
    for k in ["ca", "cb"] {
        let cl = store.crate_closure_digest(k).expect("cl");
        store
            .record_gate_run(&format!("mut_bundle:{k}"), &cl, "comp", "ok", 1, 10)
            .expect("cache");
    }
    // Give cb 2 survived mutants so prioritize=true orders cb before ca
    for id in ["s1", "s2"] {
        store
            .record_mutant_run(&MutantRunRecord {
                mut_id: id,
                unit: "cb",
                closure_digest: "cl",
                compiler_digest: "comp",
                status: "survived",
                killer: "none",
                total_ns: 1,
            })
            .expect("surv");
    }
    let rep =
        run_bundled_mutations_with_options(&store, ws.path(), "HEAD~1", "comp", 0, 80.0, true)
            .expect("cached run");
    assert!(rep.passed);
    assert_eq!(rep.crates.len(), 2);
    assert_eq!(rep.crates[0].crate_name, "cb");
    assert_eq!(rep.crates[1].crate_name, "ca");
    assert!(
        rep.crates
            .iter()
            .all(|c| c.cached && (c.score_pct - 100.0).abs() < 1e-6)
    );
}
