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
