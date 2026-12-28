//! Round-2 mutation-killing tests for `repo_index/metrics.rs`, `repo_index/gates.rs`,
//! and `loop_leak.rs`.
#![forbid(unsafe_code)]
#![cfg(not(target_arch = "wasm32"))]

use prpl_constants::graph::{
    EDGE_IDX_FN, EDGE_IDX_FN_ALLOC, EDGE_IDX_LOOP_REWIND_STATUS, EDGE_IDX_MUT_SITE,
    EDGE_IDX_SECURITY, OWNERSHIP_TOML_REL, STRIDE_TOML_REL,
};
use prpl_query::SqliteHyperGraph;
use prpl_query::loop_leak::check_loop_memory_leaks;
use prpl_query::repo_index::{index_repo, run_quality_gates};
use prpl_test_support::{TempWorkspace, minimal_manifest, minimal_workspace_manifest};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write as _;

fn open_store(ws: &TempWorkspace) -> SqliteHyperGraph {
    SqliteHyperGraph::open(&ws.path().join("graph.sqlite")).expect("open sqlite hypergraph")
}

fn query_fn_info(store: &SqliteHyperGraph) -> Vec<(String, String, String, String, i64)> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n2.key AS TEXT), CAST(n3.key AS TEXT), CAST(n4.key AS TEXT),
                    CAST(n5.key AS TEXT), e.samples
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = ?1
             JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
             JOIN nodes n2 ON n2.id = i2.node_id
             JOIN incidence i3 ON i3.edge_id = e.id AND i3.position = 3
             JOIN nodes n3 ON n3.id = i3.node_id
             JOIN incidence i4 ON i4.edge_id = e.id AND i4.position = 4
             JOIN nodes n4 ON n4.id = i4.node_id
             JOIN incidence i5 ON i5.edge_id = e.id AND i5.position = 5
             JOIN nodes n5 ON n5.id = i5.node_id
             ORDER BY 1",
        )
        .expect("prep fn");
    stmt.query_map([EDGE_IDX_FN.as_bytes()], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    })
    .expect("q fn")
    .map(|r| r.expect("row"))
    .collect()
}

fn query_edge_pos(store: &SqliteHyperGraph, kind: &str, pos: i64) -> Vec<String> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(np.key AS TEXT)
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = ?1
             JOIN incidence ip ON ip.edge_id = e.id AND ip.position = ?2
             JOIN nodes np ON np.id = ip.node_id
             ORDER BY 1",
        )
        .expect("prep pos");
    stmt.query_map(rusqlite::params![kind.as_bytes(), pos], |r| r.get(0))
        .expect("q pos")
        .map(|r| r.expect("row"))
        .collect()
}

fn setup_passing_repo(ws: &TempWorkspace) {
    let ws_toml = format!(
        "{}\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
        minimal_workspace_manifest(&["crates/demo"])
    );
    ws.write_file("Cargo.toml", &ws_toml);
    let crate_toml = format!(
        "{}\n[lints]\nworkspace = true\n",
        minimal_manifest("demo", "0.1.0")
    );
    ws.write_file("crates/demo/Cargo.toml", &crate_toml);
    ws.write_file(STRIDE_TOML_REL, "[[control]]\nid = \"STRIDE-001\"\n");
    ws.write_file("formal/proof.smt2", "(check-sat)\n");
}

#[test]
fn metrics_brace_comments_quotes_chars_nesting_and_non_brace_lang() {
    let ws = TempWorkspace::new("metrics_brace_r2");
    ws.write_file(
        "crates/demo/src/lib.rs",
        r#"
pub fn quoted_and_nested(x: i32) -> i32 {
    // if x == 1 { while x > 0 { } }
    /* if x == 2 { for i in 0..1 { } } */
    * // star comment line
    let s = "escaped \" { if x == 3 { } }";
    let c1 = '{';
    let c2 = '\'';
    let c3 = '}';
    if x > 0 {
        for _ in 0..1 {
            while x > 1 {
                match x {
                    _ => {
                        return 1;
                    }
                }
            }
        }
    } else {
        return 0;
    }
    if x < 0 {
        return -1;
    }
    let _ = (s, c1, c2, c3);
    0
}

#[cfg(test)]
mod tests {
    fn after_cfg_test() {}
}
"#,
    );
    // Shell script is NOT a brace language -> must not emit idx:fn edges.
    ws.write_file(
        "scripts/run.sh",
        "function sh_fn() {\n  if [ 1 -eq 1 ]; then echo ok; fi\n}\n",
    );

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");

    let fns = query_fn_info(&store);
    assert_eq!(
        fns.len(),
        1,
        "only quoted_and_nested, not #[cfg(test)] or .sh: {fns:?}"
    );
    let (key, cc_b, len_b, nest_b, cc) = &fns[0];
    assert_eq!(key, "fn:crates/demo/src/lib.rs::quoted_and_nested");
    assert_eq!(cc_b, "cc_bucket:ok");
    assert_eq!(len_b, "fnlen_bucket:ok");
    // Depth: if(1) -> for(2) -> while(3) -> match(4) => max_nest == 4 (ok, not over_4).
    assert_eq!(nest_b, "nesting_bucket:ok");
    // CC = 1 + if + for + while + match + if = 6.
    assert_eq!(*cc, 6);
}

fn seed_mut_extract_workspace(ws: &TempWorkspace) {
    ws.write_file(
        "crates/demo/src/ops.rs",
        "pub fn ops(a: i32, b: i32) -> i32 {\n\
         if a > 0 { let _ = 1; }\n\
         let x = if b > 0 { 1 } else { 2 };\n\
         let c1 = a == b;\n\
         let c2 = a != b;\n\
         let c3 = a >= b;\n\
         let c4 = a <= b;\n\
         let plain = a + b;\n\
         let _ = (c1, c2, c3, c4, plain);\n\
         return x;\n\
         }\n",
    );
    ws.write_file("crates/demo/src/sec19.rs", "let k = \"AKIA1234\";\n");
    ws.write_file("crates/demo/src/sec20.rs", "let k = \"AKIA12345\";\n");
    ws.write_file(
        "runtime/c11/sample.c",
        "int *good_c_fn(int x) {\n\
         if (x) { return 0; }\n\
         return 0;\n\
         }\n\
         if (1) { }\n\
         for (int i = 0; i < 1; i++) { }\n\
         while (0) { }\n\
         switch (1) { }\n\
         else { }\n\
         #define M(a) { }\n\
         int proto(int x);\n\
         int bad-name(int x) { return 0; }\n",
    );
    ws.write_file(
        "web/app.js",
        "function named_js(a) {\n  return a;\n}\n\
         export const arrow_js = (a) => {\n  return a;\n};\n\
         const not_arrow = 42;\n\
         function (a) {\n  return a;\n}\n",
    );
}

#[test]
fn metrics_mut_sites_secret_len_boundary_and_c_js_extractors() {
    let ws = TempWorkspace::new("metrics_mut_extract_r2");
    seed_mut_extract_workspace(&ws);

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");

    let mut_ops = query_edge_pos(&store, EDGE_IDX_MUT_SITE, 4);
    assert_eq!(
        mut_ops
            .iter()
            .filter(|s| s.as_str() == "mut_op:cond")
            .count(),
        3
    );
    assert_eq!(
        mut_ops
            .iter()
            .filter(|s| s.as_str() == "mut_op:cmp")
            .count(),
        4
    );
    assert!(
        mut_ops
            .iter()
            .filter(|s| s.as_str() == "mut_op:return")
            .count()
            >= 1
    );

    let mut_ids = query_edge_pos(&store, EDGE_IDX_MUT_SITE, 5);
    assert!(!mut_ids.is_empty());
    for id in &mut_ids {
        assert_eq!(id.strip_prefix("mut_id:").expect("prefix").len(), 16);
    }
    let mut_vec_cnt: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM node_vectors WHERE vec_kind = 'mut_site_v1'",
            [],
            |r| r.get(0),
        )
        .expect("mut vec cnt");
    assert!(mut_vec_cnt >= 7);

    let sec_files = query_edge_pos(&store, EDGE_IDX_SECURITY, 1);
    assert_eq!(sec_files, vec!["file:crates/demo/src/sec20.rs"]);

    let fn_keys: Vec<String> = query_fn_info(&store).into_iter().map(|r| r.0).collect();
    assert!(fn_keys.contains(&"fn:runtime/c11/sample.c::good_c_fn".to_string()));
    assert!(
        !fn_keys
            .iter()
            .any(|k| k.contains("bad-name") || k.contains("proto"))
    );
    assert!(fn_keys.contains(&"fn:web/app.js::named_js".to_string()));
    assert!(fn_keys.contains(&"fn:web/app.js::arrow_js".to_string()));
    assert!(!fn_keys.iter().any(|k| k.contains("not_arrow")));
}

#[test]
fn metrics_python_comments_consecutive_defs_and_nesting_boundary() {
    let ws = TempWorkspace::new("metrics_py_r2");
    ws.write_file(
        "scripts/mod.py",
        concat!(
            "# top comment\n",
            "def first(x):\n",
            "    # inner comment\n",
            "\n",
            "    if x:\n",
            "        if x:\n",
            "            if x:\n",
            "                return x\n",
            "def second(y):\n",
            "    if y:\n",
            "        if y:\n",
            "            if y:\n",
            "                if y:\n",
            "                    return y\n",
        ),
    );

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");

    let fns = query_fn_info(&store);
    assert_eq!(fns.len(), 2, "expected 2 python defs: {fns:?}");
    let first = fns
        .iter()
        .find(|r| r.0.ends_with("::first"))
        .expect("first");
    let second = fns
        .iter()
        .find(|r| r.0.ends_with("::second"))
        .expect("second");
    // first: max indent=16 -> rel_nest = 16/4 = 4 (ok).
    assert_eq!(first.3, "nesting_bucket:ok");
    // second: max indent=20 -> rel_nest = 20/4 = 5 (>4 -> over_4).
    assert_eq!(second.3, "nesting_bucket:over_4");
    assert_eq!(first.4, 4); // 1 + 3 ifs
    assert_eq!(second.4, 5); // 1 + 4 ifs
}

fn seed_gate_fixtures(ws: &TempWorkspace) {
    setup_passing_repo(ws);
    ws.write_file(
        "vendor_dir/sub/v.rs",
        "pub fn v() { let _ = std::env::var(\"V\"); }\n",
    );
    let mut sha = Sha256::new();
    let vbytes = std::fs::read(ws.path().join("vendor_dir/sub/v.rs")).expect("read v");
    sha.update(b"vendor_dir/sub/v.rs");
    sha.update(b"\0");
    sha.update(Sha256::digest(&vbytes));
    let v_digest = format!("{:x}", sha.finalize());
    ws.write_file(
        OWNERSHIP_TOML_REL,
        &format!(
            "[[complexity.vendor]]\nscope = \"vendor_dir\"\nsha256 = \"{v_digest}\"\n\
             [[complexity.vendor]]\nscope = \"vendor_nosha\"\nsha256 = \"\"\n"
        ),
    );
    let mut big = String::new();
    for i in 0..1010 {
        let _ = writeln!(big, "const x{i} = {i};");
    }
    ws.write_file("site/big.js", &big);
    ws.write_file("web/pkg/big.js", &big);
    ws.write_file("web/vendor/big.js", &big);
    ws.write_file(
        "editors/ext.ts",
        "function big_ed(x) {\n  if (x && x && x && x && x && x && x && x && x && x && x && x && x && x && x && x) { return 1; }\n  return 0;\n}\n",
    );
    std::fs::create_dir_all(ws.path().join("crates/empty_dir")).expect("mkdir");
    ws.write_file("scripts/env.py", "x = getenv(\"OK\")\n");
    ws.write_file(
        "tests/env_test.rs",
        "fn t() { let _ = std::env::var(\"T\"); }\n",
    );
    ws.write_file(
        "crates/demo/src/repo_index/env.rs",
        "fn r() { let _ = std::env::var(\"R\"); }\n",
    );
    ws.write_file(
        "crates/demo/src/bad_env.rs",
        "pub fn b() { let _ = std::env::var(\"BAD\"); }\n",
    );
    ws.write_file(
        "crates/demo/src/cc_only.rs",
        "pub fn cc_only(x: i32) -> i32 {\n  if x > 0 && x > 1 && x > 2 && x > 3 && x > 4 && x > 5 && x > 6 && x > 7 && x > 8 && x > 9 && x > 10 && x > 11 && x > 12 && x > 13 && x > 14 && x > 15 { return 1; }\n  0\n}\n",
    );
    ws.write_file("examples/sec_scan.prpl", "fn ok(): int { return 0 }\n");
    ws.write_prpl(
        "tests/while_leak.prpl",
        "fn w(): int {\n  let mut out = [0]\n  for true {\n    out.push(1)\n    let _ = [1]\n  }\n  return 0\n}\n",
    );
    ws.write_prpl(
        "crates/demo/src/for_each_ok.prpl",
        "fn f(xs: int[]): int {\n  let mut out = [0]\n  for x in xs {\n    out.push(x)\n    let _ = [x]\n  }\n  return 0\n}\n",
    );
}

#[test]
fn gates_vendor_dirs_exclusions_buckets_and_error_paths() {
    let ws = TempWorkspace::new("gates_r2");
    seed_gate_fixtures(&ws);

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    store
        .record_edge(
            &[
                EDGE_IDX_SECURITY,
                "file:examples/sec_scan.prpl",
                "rule:test",
            ],
            1,
            0,
        )
        .expect("sec1");
    store
        .record_edge(
            &[
                EDGE_IDX_SECURITY,
                "file:crates/demo/src/repo_index/x.rs",
                "rule:test",
            ],
            1,
            0,
        )
        .expect("sec2");

    let report = run_quality_gates(&store, ws.path(), "digest_r2").expect("gates");
    assert!(
        report.elapsed_ms < 60_000,
        "elapsed_ms={}",
        report.elapsed_ms
    );
    let adv = prpl_query::repo_index::collect_heuristic_fn_advisories(&store, ws.path())
        .expect("advisories");
    let rules: Vec<(&str, &str)> = report
        .violations
        .iter()
        .chain(adv.iter())
        .map(|v| (v.rule.as_str(), v.subject.as_str()))
        .collect();
    assert!(
        rules
            .iter()
            .any(|(r, s)| *r == "max_cc" && s.contains("cc_only"))
    );
    assert!(
        !rules
            .iter()
            .any(|(r, _)| *r == "max_fn_lines" || *r == "max_nesting")
    );
    assert!(
        !rules
            .iter()
            .any(|(r, _)| *r == "max_file_lines" || *r == "secret")
    );
    assert!(
        !rules
            .iter()
            .any(|(r, _)| *r == "unsafe_forbid" || *r == "loop_transitive_alloc_leak")
    );
    assert_eq!(
        rules
            .iter()
            .filter(|(r, _)| *r == "unreviewed_env_read")
            .count(),
        1
    );

    // Dropping nodes table makes run_quality_gates return Err (kills unwrap-try).
    store.conn().execute("DROP TABLE nodes", []).expect("drop");
    assert!(run_quality_gates(&store, ws.path(), "d").is_err());
}

const LEAKS_R2_PRPL: &str = r"
use `std/queue`

fn helper(v: int): int {
    let _ = [v]
    return v
}

fn clean_and_managed(items: int[]): int {
    let mut ring: Ring<int> = queue.ring(4)
    let mut s = 0
    for i in 0..3 {
        s = s + 1
        ring = queue.ring(4)
        ring.push(i)
        let _ = `plain_no_interp`
    }
    return s
}

fn outer_mutate_and_comprehension(items: int[]): int {
    let mut acc = [0]
    let comp = for i in 0..2 {
        i
    }
    for x in items {
        acc.push(x)
        let _ = `val={clone(x)}`
        let _ = clone(x) |> helper
        let _ = [clone(x)]
        let _ = (clone(x) + clone(x)) or clone(x)
        let _ = acc[clone(x)]
        let _ = x > 0? clone(x): clone(x)
        let _ = { k: clone(x) }
    }
    let _ = comp
    return 0
}

fn closure_and_cap(items: int[]): int {
    for x in items cap 4 {
        let _ = [x]
    }
    for x in items {
        let f = (v: int) => v + 1
        let _ = f(x)
    }
    return 0
}
";

#[test]
fn loop_leak_rewind_reasons_managed_bindings_and_subexpr_allocs() {
    let ws = TempWorkspace::new("loop_leak_r2");
    ws.write_prpl("crates/demo/src/leaks.prpl", LEAKS_R2_PRPL);

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");

    let reasons = query_edge_pos(&store, EDGE_IDX_LOOP_REWIND_STATUS, 5);
    assert!(reasons.contains(&"rewind_reason:arena_clean".to_string()));
    assert!(reasons.contains(&"rewind_reason:outer_mutating_method".to_string()));
    assert!(reasons.contains(&"rewind_reason:for_each_cap".to_string()));
    assert!(reasons.contains(&"rewind_reason:closure_or_indirect".to_string()));

    let allocs = query_edge_pos(&store, EDGE_IDX_FN_ALLOC, 3);
    assert!(
        allocs
            .iter()
            .filter(|a| a.as_str() == "alloc_kind:clone")
            .count()
            >= 8
    );
    assert!(
        allocs
            .iter()
            .filter(|a| a.as_str() == "alloc_kind:text")
            .count()
            >= 1
    );
    assert!(
        allocs
            .iter()
            .filter(|a| a.as_str() == "alloc_kind:list")
            .count()
            >= 2
    );

    let leaks = check_loop_memory_leaks(&store, &BTreeMap::new()).expect("leaks");
    assert!(
        leaks
            .iter()
            .any(|v| v.detail.contains("outer_mutating_method"))
    );
    assert!(leaks.iter().any(|v| v.detail.contains("for_each_cap")));
    assert!(
        leaks
            .iter()
            .any(|v| v.detail.contains("closure_or_indirect"))
    );
    // clean_and_managed must NOT appear in leaks.
    assert!(
        !leaks
            .iter()
            .any(|v| v.subject.contains("clean_and_managed"))
    );
}
