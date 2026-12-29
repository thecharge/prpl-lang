//! Hypergraph loop memory-leak detection & prevention CTE tests.
#![cfg(not(target_arch = "wasm32"))]

use prpl_query::SqliteHyperGraph;
use prpl_query::loop_leak::check_loop_memory_leaks;
use prpl_query::repo_index::index_repo;
use prpl_query::uuid_v7;
use std::collections::BTreeMap;
use std::fs;

#[test]
fn recursive_cte_detects_two_hop_and_cyclic_loop_leaks_and_clears_when_bounded() {
    let dir = std::env::temp_dir().join(format!("prpl-leak-cte-{}", uuid_v7()));
    fs::create_dir_all(dir.join("examples/leak_case")).unwrap();

    // 1. Two-hop transitive allocation in a non-rewinding loop (mut param call)
    let leaky = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-query/loop_leak_gate_recursive_cte_detects_two_hop_and_cyclic_loop_le.prpl"
    ));
    let file = dir.join("examples/leak_case/main.prpl");
    fs::write(&file, leaky).unwrap();

    let db_path = dir.join("graph.sqlite");
    let mut store = SqliteHyperGraph::open(&db_path).unwrap();
    index_repo(&mut store, &dir).unwrap();

    let violations = check_loop_memory_leaks(&store, &BTreeMap::new()).unwrap();
    assert!(
        violations
            .iter()
            .any(|v| v.rule == "loop_transitive_alloc_leak"
                && v.detail.contains("alloc_kind:record")),
        "expected two-hop record allocation leak, got: {violations:?}"
    );

    // 2. Cyclic call graph (f <-> g) must terminate and still detect allocation
    let cyclic = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-query/loop_leak_gate_outer.prpl"
    ));
    fs::write(&file, cyclic).unwrap();
    index_repo(&mut store, &dir).unwrap();
    let cyclic_v = check_loop_memory_leaks(&store, &BTreeMap::new()).unwrap();
    assert!(
        !cyclic_v.is_empty(),
        "cyclic call graph must terminate and report leak"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn recursive_cte_clears_on_rewindable_and_mem_limit_bounded_loops() {
    let dir = std::env::temp_dir().join(format!("prpl-leak-ok-{}", uuid_v7()));
    fs::create_dir_all(dir.join("examples/leak_case")).unwrap();
    let file = dir.join("examples/leak_case/main.prpl");
    let db_path = dir.join("graph.sqlite");
    let mut store = SqliteHyperGraph::open(&db_path).unwrap();

    // 3. Rewindable pure loop (no mut param / no outer container mutation) -> 0 violations
    let clean = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-query/loop_leak_gate_recursive_cte_clears_on_rewindable_and_mem_limit.prpl"
    ));
    fs::write(&file, clean).unwrap();
    index_repo(&mut store, &dir).unwrap();
    let clean_v = check_loop_memory_leaks(&store, &BTreeMap::new()).unwrap();
    assert!(clean_v.is_empty(), "rewindable loop must pass: {clean_v:?}");

    // 4. Bounded with mem.limit -> 0 violations
    let bounded = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-query/loop_leak_gate_outer_2.prpl"
    ));
    fs::write(&file, bounded).unwrap();
    index_repo(&mut store, &dir).unwrap();
    let bounded_v = check_loop_memory_leaks(&store, &BTreeMap::new()).unwrap();
    assert!(
        bounded_v.is_empty(),
        "mem.limit-bounded loop must pass: {bounded_v:?}"
    );

    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn loop_leak_indexer_exercises_all_ast_forms() {
    let dir = std::env::temp_dir().join(format!("prpl-leak-forms-{}", uuid_v7()));
    fs::create_dir_all(dir.join("examples/forms")).unwrap();
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-query/loop_leak_gate_loop_leak_indexer_exercises_all_ast_forms.prpl"
    ));
    fs::write(dir.join("examples/forms/main.prpl"), src).unwrap();
    let mut store = SqliteHyperGraph::open(&dir.join("graph.sqlite")).unwrap();
    index_repo(&mut store, &dir).unwrap();
    let violations = check_loop_memory_leaks(&store, &BTreeMap::new()).unwrap();
    assert!(!violations.is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn sqlite_covering_index_and_range_delete_preserve_sibling_vectors() {
    let dir = std::env::temp_dir().join(format!("prpl-perf-plan-{}", uuid_v7()));
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/a.rs"), "pub fn alpha() -> i32 { 1 }\n").unwrap();
    fs::write(dir.join("src/a_other.rs"), "pub fn beta() -> i32 { 2 }\n").unwrap();

    let mut store = SqliteHyperGraph::open(&dir.join("graph.sqlite")).unwrap();
    let idx = index_repo(&mut store, &dir).unwrap();
    assert_eq!(idx.parser_coverage.get("rust").map(|c| c.files), Some(2));
    assert_eq!(
        idx.parser_coverage.get("rust").map(|c| c.functions),
        Some(2)
    );

    let has_pos_idx: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='incidence_by_node_pos'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        has_pos_idx, 1,
        "covering index incidence_by_node_pos must exist"
    );

    // Verify BLOB range-scan delete removes only src/a.rs vectors and preserves src/a_other.rs.
    let before_other: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM node_vectors nv JOIN nodes n ON n.id = nv.node_id \
             WHERE CAST(n.key AS TEXT) LIKE 'fn:src/a_other.rs::%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    store.delete_static_file_edges("file:src/a.rs").unwrap();
    let after_a: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM node_vectors nv JOIN nodes n ON n.id = nv.node_id \
             WHERE CAST(n.key AS TEXT) LIKE 'fn:src/a.rs::%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let after_other: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM node_vectors nv JOIN nodes n ON n.id = nv.node_id \
             WHERE CAST(n.key AS TEXT) LIKE 'fn:src/a_other.rs::%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(after_a, 0, "deleted file vectors must be removed");
    assert_eq!(
        after_other, before_other,
        "sibling file vectors must survive range delete"
    );

    fs::remove_dir_all(dir).unwrap();
}
