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
    let leaky = r"
fn inner(x: int): { v: int } {
    return { v: x + 1 }
}

fn outer(mut acc: int[], i: int): int {
    let r = inner(i)
    acc[0] = r.v
    return r.v
}

let mut buf = [0]
for i in 0..1000 {
    let _ = outer(mut buf, i)
}
";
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
    let cyclic = r"
fn g(n: int): { v: int } {
    if n <= 0 { return { v: 1 } }
    return f(n - 1)
}
fn f(n: int): { v: int } {
    return g(n)
}
fn run(mut acc: int[], i: int): int {
    let r = f(i)
    acc[0] = r.v
    return r.v
}
let mut buf = [0]
for i in 0..10 {
    let _ = run(mut buf, i)
}
";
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
    let clean = r"
fn inner(x: int): { v: int } {
    return { v: x + 1 }
}
fn outer(i: int): int {
    let r = inner(i)
    return r.v
}
let mut total = 0
for i in 0..1000 {
    total = total + outer(i)
}
";
    fs::write(&file, clean).unwrap();
    index_repo(&mut store, &dir).unwrap();
    let clean_v = check_loop_memory_leaks(&store, &BTreeMap::new()).unwrap();
    assert!(clean_v.is_empty(), "rewindable loop must pass: {clean_v:?}");

    // 4. Bounded with mem.limit -> 0 violations
    let bounded = r"
use `std/mem`
fn inner(x: int): { v: int } { return { v: x } }
fn outer(mut acc: int[], i: int): int {
    let r = inner(i)
    acc[0] = r.v
    return r.v
}
let mut buf = [0]
mem.limit(2<MB>) {
    for i in 0..1000 {
        let _ = outer(mut buf, i)
    }
}
";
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
    let src = r"
use `std/board`
use `std/text`
fn helper(x: int): text {
    let s = `val={x}`
    let y = x > 0? text.concat(s, `!`): `zero`
    return y
}
export fn run_all(items: int[]): int {
    let b: Board<text> = board.open()
    let mut out = [0]
    let f = (v: int) => v + 1
    let mut i = 0
    for i < items.len {
        let v = items[i]
        if v == 1 {
            out = [v]
        } else if v == 2 {
            board.put(b, `k`, helper(v))
        } else {
            let _ = v |> f
        }
        i = i + 1
    }
    let collected = for x in items {
        yield x + 1
    }
    let _ = collected.len
    return i
}
";
    fs::write(dir.join("examples/forms/main.prpl"), src).unwrap();
    let mut store = SqliteHyperGraph::open(&dir.join("graph.sqlite")).unwrap();
    index_repo(&mut store, &dir).unwrap();
    let violations = check_loop_memory_leaks(&store, &BTreeMap::new()).unwrap();
    assert!(!violations.is_empty());
    fs::remove_dir_all(dir).unwrap();
}
