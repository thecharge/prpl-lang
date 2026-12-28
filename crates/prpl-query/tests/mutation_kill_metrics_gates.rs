//! Mutation-killing integration tests for `repo_index/metrics.rs` and `repo_index/gates.rs`.
#![forbid(unsafe_code)]
#![cfg(not(target_arch = "wasm32"))]

use prpl_constants::graph::{
    EDGE_IDX_ENV_READ, EDGE_IDX_FILE, EDGE_IDX_FN, EDGE_IDX_MUT_SITE, EDGE_IDX_SECURITY,
    OWNERSHIP_TOML_REL, STRIDE_TOML_REL,
};
use prpl_query::SqliteHyperGraph;
use prpl_query::repo_index::{index_repo, run_quality_gates};
use prpl_test_support::{TempWorkspace, minimal_manifest, minimal_workspace_manifest};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

fn open_store(ws: &TempWorkspace) -> SqliteHyperGraph {
    SqliteHyperGraph::open(&ws.path().join("graph.sqlite")).expect("open sqlite hypergraph")
}

fn query_file_rows(store: &SqliteHyperGraph) -> Vec<(String, String, String, String, i64)> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT), CAST(n3.key AS TEXT),
                    CAST(n5.key AS TEXT), e.samples
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = ?1
             JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
             JOIN nodes n1 ON n1.id = i1.node_id
             JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
             JOIN nodes n2 ON n2.id = i2.node_id
             JOIN incidence i3 ON i3.edge_id = e.id AND i3.position = 3
             JOIN nodes n3 ON n3.id = i3.node_id
             JOIN incidence i5 ON i5.edge_id = e.id AND i5.position = 5
             JOIN nodes n5 ON n5.id = i5.node_id
             ORDER BY 1",
        )
        .expect("prepare file rows");
    stmt.query_map([EDGE_IDX_FILE.as_bytes()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })
    .expect("query file rows")
    .map(|r| r.expect("row"))
    .collect()
}

fn query_fn_rows(store: &SqliteHyperGraph) -> Vec<(String, String, String, String, i64)> {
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
        .expect("prepare fn rows");
    stmt.query_map([EDGE_IDX_FN.as_bytes()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })
    .expect("query fn rows")
    .map(|r| r.expect("row"))
    .collect()
}

fn query_edge_triples(store: &SqliteHyperGraph, kind: &str) -> Vec<(String, String, String)> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT),
                    COALESCE(CAST(n4.key AS TEXT), '')
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = ?1
             JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
             JOIN nodes n1 ON n1.id = i1.node_id
             JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
             JOIN nodes n2 ON n2.id = i2.node_id
             LEFT JOIN incidence i4 ON i4.edge_id = e.id AND i4.position = 4
             LEFT JOIN nodes n4 ON n4.id = i4.node_id
             ORDER BY 1, 2, 3",
        )
        .expect("prepare triples");
    stmt.query_map([kind.as_bytes()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })
    .expect("query triples")
    .map(|r| r.expect("row"))
    .collect()
}

fn setup_clean_repo(ws: &TempWorkspace) {
    let ws_toml = format!(
        "{}\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
        minimal_workspace_manifest(&["crates/good"])
    );
    ws.write_file("Cargo.toml", &ws_toml);
    let crate_toml = format!(
        "{}\n[lints]\nworkspace = true\n",
        minimal_manifest("good", "0.1.0")
    );
    ws.write_file("crates/good/Cargo.toml", &crate_toml);
    ws.write_file(
        "crates/good/src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n",
    );
    ws.write_file(STRIDE_TOML_REL, "[spoofing]\nS1 = \"verified\"\n");
    ws.write_file("formal/proof.smt2", "(check-sat)\n");
    ws.write_file("formal/spec.qnt", "module spec {}\n");
    ws.write_file("formal/opt.opt", "rule r {}\n");
    ws.write_file("formal/model.c", "int model(void) {\n    return 0;\n}\n");
}

fn sha256_vendor_file(rel: &str, bytes: &[u8]) -> String {
    let mut digest = Sha256::new();
    let file_hash = Sha256::digest(bytes);
    digest.update(rel.as_bytes());
    digest.update(b"\0");
    digest.update(file_hash);
    format!("{:x}", digest.finalize())
}

#[test]
fn metrics_detects_all_languages_units_and_file_line_boundaries() {
    let ws = TempWorkspace::new("metrics_langs");
    let cases = [
        ("crates/alpha/src/lib.rs", "lang:rust", "crate:alpha"),
        ("examples/a.prpl", "lang:prpl", "dir:examples"),
        ("runtime/a.c", "lang:c11", "dir:runtime"),
        ("runtime/a.h", "lang:c11", "dir:runtime"),
        ("web/a.js", "lang:js", "dir:web"),
        ("web/b.mjs", "lang:js", "dir:web"),
        ("web/c.cjs", "lang:js", "dir:web"),
        ("web/d.ts", "lang:ts", "dir:web"),
        ("web/e.tsx", "lang:ts", "dir:web"),
        ("python/a.py", "lang:python", "dir:python"),
        ("scripts/a.sh", "lang:shell", "dir:scripts"),
        ("docs/a.md", "lang:md", "dir:docs"),
        ("security/a.toml", "lang:toml", "dir:security"),
        ("formal/a.smt2", "lang:formal", "dir:formal"),
        ("formal/b.qnt", "lang:formal", "dir:formal"),
        ("formal/c.opt", "lang:formal", "dir:formal"),
        ("docs/a.txt", "lang:other", "dir:docs"),
    ];
    for (rel, _, _) in cases {
        ws.write_file(rel, "line1\n");
    }
    ws.write_file(
        "crates/alpha/src/exact1000.rs",
        &"let x = 1;\n".repeat(1000),
    );
    ws.write_file("crates/alpha/src/over1001.rs", &"let x = 1;\n".repeat(1001));
    ws.write_file("docs/long.md", &"text\n".repeat(1005));

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index repo");
    let rows = query_file_rows(&store);
    for (rel, expected_lang, expected_unit) in cases {
        let fkey = format!("file:{rel}");
        let row = rows.iter().find(|r| r.0 == fkey).expect("indexed file");
        assert_eq!(row.1, expected_lang, "lang for {rel}");
        assert_eq!(row.2, expected_unit, "unit for {rel}");
        assert_eq!(row.3, "loc_bucket:ok", "bucket for {rel}");
    }
    let exact = rows
        .iter()
        .find(|r| r.0 == "file:crates/alpha/src/exact1000.rs")
        .unwrap();
    assert_eq!(exact.3, "loc_bucket:ok");
    assert_eq!(exact.4, 1000);
    let over = rows
        .iter()
        .find(|r| r.0 == "file:crates/alpha/src/over1001.rs")
        .unwrap();
    assert_eq!(over.3, "loc_bucket:over_1000");
    assert_eq!(over.4, 1001);
    let doc = rows.iter().find(|r| r.0 == "file:docs/long.md").unwrap();
    assert_eq!(doc.3, "loc_bucket:ok");
}

fn build_rust_metrics_fixture() -> String {
    let mut src = String::from(
        "// leading comment\n/* block comment */\n* star line\n\n\
         pub fn strings_and_muts(a: i32, b: i32) -> i32 {\n\
             let s = \"escaped \\\" { } if while\";\n\
             let c1 = '{';\n\
             let c2 = '\\'';\n\
             if a == b {\n\
                 return a;\n\
             } else if a != b {\n\
                 let _ = a >= b;\n\
                 let _ = a <= b;\n\
                 return b;\n\
             }\n\
             let x = if a > 0 { 1 } else { 0 };\n\
             x\n\
         }\n",
    );
    src.push_str(
        "fn nest_ok(x: i32) {\n\
             if x > 0 {\n\
                 for _ in 0..1 {\n\
                     while x > 1 {\n\
                         match x {\n\
                             _ => {}\n\
                         }\n\
                     }\n\
                 }\n\
             }\n\
         }\n\
         fn nest_deep(x: i32) {\n\
             if x > 0 {\n\
                 for _ in 0..1 {\n\
                     while x > 1 {\n\
                         loop {\n\
                             if x > 2 {\n\
                                 break;\n\
                             }\n\
                         }\n\
                     }\n\
                 }\n\
             }\n\
         }\n",
    );
    src.push_str("fn len_80() {\n");
    for _ in 0..78 {
        src.push_str("    let _ = 1;\n");
    }
    src.push_str("}\nfn len_81() {\n");
    for _ in 0..79 {
        src.push_str("    let _ = 1;\n");
    }
    src.push_str("}\nfn cc_15(a: bool) {\n");
    for _ in 0..7 {
        src.push_str("    if a && a {}\n");
    }
    src.push_str("}\nfn cc_16(a: bool) {\n");
    for _ in 0..7 {
        src.push_str("    if a || a {}\n");
    }
    src.push_str("    if a {}\n}\n#[cfg(test)]\nfn ignored_in_test() {\n    let _ = 1;\n}\n");
    src
}

#[test]
fn metrics_rust_strings_comments_cfg_test_buckets_and_mut_sites() {
    let ws = TempWorkspace::new("metrics_rust");
    ws.write_file("crates/m/src/lib.rs", &build_rust_metrics_fixture());

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index repo");
    let fns = query_fn_rows(&store);
    assert!(!fns.iter().any(|r| r.0.contains("ignored_in_test")));

    let find = |name: &str| {
        fns.iter()
            .find(|r| r.0 == format!("fn:crates/m/src/lib.rs::{name}"))
            .unwrap_or_else(|| panic!("missing fn {name} in {fns:?}"))
    };
    assert_eq!(find("nest_ok").3, "nesting_bucket:ok");
    assert_eq!(find("nest_deep").3, "nesting_bucket:over_4");
    assert_eq!(find("len_80").2, "fnlen_bucket:ok");
    assert_eq!(find("len_81").2, "fnlen_bucket:over_80");
    assert_eq!(find("cc_15").1, "cc_bucket:ok");
    assert_eq!(find("cc_15").4, 15);
    assert_eq!(find("cc_16").1, "cc_bucket:over_15");
    assert_eq!(find("cc_16").4, 16);

    let muts = query_edge_triples(&store, EDGE_IDX_MUT_SITE);
    assert!(muts.iter().any(|(_, _, op)| op == "mut_op:cond"));
    assert!(muts.iter().any(|(_, _, op)| op == "mut_op:return"));
    assert!(muts.iter().any(|(_, _, op)| op == "mut_op:cmp"));
    assert!(store.vector_count().expect("vector count") >= 6);
}

#[test]
fn metrics_c11_js_ts_and_python_extract_functions_and_complexity() {
    let ws = TempWorkspace::new("metrics_polyglot");
    ws.write_file(
        "runtime/mod.c",
        "int *ptr_fn(int x) {\n    if (x > 0) {\n        return 0;\n    }\n    for (int i = 0; i < 1; i++) {}\n    while (0) {}\n    switch (x) { default: break; }\n    return 0;\n}\n",
    );
    ws.write_file(
        "web/app.ts",
        "function plainFn(x: number) {\n    return x;\n}\n\
         export function exportedFn(x: number) {\n    if (x == 1) { return x; }\n    return 0;\n}\n\
         export const arrowExport = (x: number) => {\n    return x;\n};\n\
         const arrowConst = (x: number) => {\n    return x;\n};\n\
         let arrowLet = (x: number) => {\n    return x;\n};\n\
         const notAFn = 42;\n",
    );
    let mut py = String::from(
        "# header\n\ndef py_one(x):\n    if x > 0 and x < 10:\n        return 1\n    elif x < 0 or x == 99:\n        for i in range(2):\n            while i > 0:\n                try:\n                    pass\n                except Exception:\n                    pass\n",
    );
    py.push_str(
        "async def py_deep(x):\n    if x:\n        if x:\n            if x:\n                if x:\n                    if x:\n                        return x\n",
    );
    ws.write_file("python/mod.py", &py);

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index repo");
    let fns = query_fn_rows(&store);
    let names: Vec<&str> = fns.iter().map(|r| r.0.as_str()).collect();
    assert!(names.contains(&"fn:runtime/mod.c::ptr_fn"));
    assert!(names.contains(&"fn:web/app.ts::plainFn"));
    assert!(names.contains(&"fn:web/app.ts::exportedFn"));
    assert!(names.contains(&"fn:web/app.ts::arrowExport"));
    assert!(names.contains(&"fn:web/app.ts::arrowConst"));
    assert!(names.contains(&"fn:web/app.ts::arrowLet"));
    assert!(!names.iter().any(|n| n.contains("notAFn")));

    let py_one = fns
        .iter()
        .find(|r| r.0 == "fn:python/mod.py::py_one")
        .expect("py_one");
    assert!(py_one.4 >= 8, "expected python CC >= 8, got {}", py_one.4);
    let py_deep = fns
        .iter()
        .find(|r| r.0 == "fn:python/mod.py::py_deep")
        .expect("py_deep");
    assert_eq!(py_deep.3, "nesting_bucket:over_4");
}

#[test]
fn metrics_secrets_and_env_read_filters_comments_examples_and_fixtures() {
    let ws = TempWorkspace::new("metrics_sec_env");
    let real_key = format!("{}{}", "AKIA", "0123456789ABCDEF1234");
    let example_key = format!("{}{}", "AKIA", "IOSFODNN7EXAMPLE1234");
    let env_call = format!("std::env::var(\"{}\")", "CUSTOM_KEY");
    let getenv_call = format!("getenv(\"{}\")", "C_KEY");

    let rs_src = format!(
        "fn check() {{\n\
             let _k = \"{real_key}\";\n\
\"AKIA123\";\n\
             // let _commented = \"{real_key}\";\n\
             let _ex = \"{example_key}\";\n\
             let _e = {env_call};\n\
             // let _ce = {env_call};\n\
         }}\n"
    );
    ws.write_file("crates/app/src/lib.rs", &rs_src);
    ws.write_file(
        "runtime/env.c",
        &format!("void f(void) {{ {getenv_call}; }}\n"),
    );
    ws.write_file("examples/sec_scan.prpl", &format!("let k = `{real_key}`\n"));
    ws.write_file(
        "crates/app/src/repo_index/fixture.rs",
        &format!("const K: &str = \"{real_key}\";\n"),
    );
    ws.write_file("docs/notes.md", &format!("{real_key}\n{env_call}\n"));

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index repo");

    let sec = query_edge_triples(&store, EDGE_IDX_SECURITY);
    assert_eq!(sec.len(), 1, "only one real secret expected: {sec:?}");
    assert_eq!(sec[0].0, "file:crates/app/src/lib.rs");
    assert_eq!(sec[0].1, "rule:hardcoded_aws_key");

    let env_reads = query_edge_triples(&store, EDGE_IDX_ENV_READ);
    assert_eq!(
        env_reads.len(),
        2,
        "expected Rust + C env reads: {env_reads:?}"
    );
    assert!(
        env_reads
            .iter()
            .any(|r| r.0 == "file:crates/app/src/lib.rs")
    );
    assert!(env_reads.iter().any(|r| r.0 == "file:runtime/env.c"));
}

#[test]
fn gates_clean_repo_passes_and_missing_inventory_fails() {
    let ws = TempWorkspace::new("gates_inventory");
    setup_clean_repo(&ws);
    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index repo");

    let report = run_quality_gates(&store, ws.path(), "comp-1").expect("run gates");
    assert!(
        report.passed,
        "expected clean repo to pass: {:?}",
        report.violations
    );
    assert!(report.violations.is_empty());
    assert_eq!(report.stride_controls, 1);
    assert_eq!(report.formal_artifacts, 4);
    let stats = store.stats().expect("stats");
    assert!(
        stats
            .gates
            .iter()
            .any(|g| g.gate == "graph-gates" && g.status == "ok")
    );

    // Remove STRIDE and formal artifacts -> fail
    std::fs::remove_file(ws.path().join(STRIDE_TOML_REL)).expect("remove stride");
    std::fs::remove_dir_all(ws.path().join("formal")).expect("remove formal");
    index_repo(&mut store, ws.path()).expect("reindex");
    let fail = run_quality_gates(&store, ws.path(), "comp-1").expect("run gates fail");
    assert!(!fail.passed);
    assert!(fail.violations.iter().any(|v| v.rule == "stride_inventory"));
    assert!(fail.violations.iter().any(|v| v.rule == "formal_inventory"));
    let stats2 = store.stats().expect("stats2");
    assert!(
        stats2
            .gates
            .iter()
            .any(|g| g.gate == "graph-gates" && g.status == "error")
    );
}

#[test]
fn gates_file_len_complexity_buckets_exemptions_and_recovery() {
    let ws = TempWorkspace::new("gates_complexity");
    setup_clean_repo(&ws);
    // Over-1000 file in crates (triggers max_file_lines) and in web/vendor (exempt)
    ws.write_file("crates/good/src/big.rs", &"let x = 1;\n".repeat(1001));
    ws.write_file("web/vendor/big.js", &"const x = 1;\n".repeat(1001));

    // Over-CC, over-80-lines, over-4-nesting in crates/good/src/bad.rs
    let mut bad_rs = String::from("pub fn bad_fn(a: bool) {\n");
    for _ in 0..8 {
        bad_rs.push_str("    if a || a {}\n");
    }
    bad_rs.push_str("    if a {\n        if a {\n            if a {\n                if a {\n                    if a {\n                    }\n                }\n            }\n        }\n    }\n");
    for _ in 0..75 {
        bad_rs.push_str("    let _ = 1;\n");
    }
    bad_rs.push_str("}\n");
    ws.write_file("crates/good/src/bad.rs", &bad_rs);
    // Exempt paths with same violations: editors/, tests/, crates/good/tests/, examples/, scripts/
    for exempt in [
        "editors/e.ts",
        "tests/t.rs",
        "crates/good/tests/it.rs",
        "crates/good/src/foo_test.rs",
        "crates/good/src/foo_tests.rs",
        "crates/good/src/test_helper.rs",
        "examples/ex.rs",
        "benchmarks/b.rs",
        "scripts/s.rs",
        "tooling/t.rs",
    ] {
        ws.write_file(exempt, &bad_rs);
    }
    let bad_prpl = (0..16).fold(String::from("fn complex(x: int): int {\n"), |mut s, i| {
        let _ = writeln!(s, "    if x == {i} {{ return {i} }}");
        s
    }) + "    return 0\n}\n";
    ws.write_prpl("examples/prpl_task/t.prpl", &bad_prpl);
    ws.write_prpl("examples/other/o.prpl", &bad_prpl);

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    let report = run_quality_gates(&store, ws.path(), "comp-1").expect("gates");
    let adv = prpl_query::repo_index::collect_heuristic_fn_advisories(&store, ws.path()).unwrap();
    assert!(!report.passed);
    let mut rules: Vec<&str> = report.violations.iter().map(|v| v.rule.as_str()).collect();
    rules.extend(adv.iter().map(|v| v.rule.as_str()));
    for expected in ["max_file_lines", "max_cc", "max_fn_lines", "max_nesting"] {
        assert!(rules.contains(&expected), "missing {expected}");
    }
    assert!(
        report
            .violations
            .iter()
            .any(|v| v.subject.contains("examples/prpl_task/t.prpl"))
    );
    assert!(
        !report
            .violations
            .iter()
            .any(|v| v.subject.contains("examples/other/"))
    );
    assert!(
        !report
            .violations
            .iter()
            .any(|v| v.subject.contains("editors/"))
    );
    assert!(
        !report
            .violations
            .iter()
            .any(|v| v.subject.contains("web/vendor/"))
    );

    // Recover all violations (fresh index confirms clean state)
    ws.write_file("crates/good/src/big.rs", "pub fn ok() {}\n");
    ws.write_file("crates/good/src/bad.rs", "pub fn ok() {}\n");
    ws.write_prpl(
        "examples/prpl_task/t.prpl",
        "fn simple(x: int): int { return x }\n",
    );
    let mut clean_store =
        SqliteHyperGraph::open(&ws.path().join("clean.sqlite")).expect("clean db");
    index_repo(&mut clean_store, ws.path()).expect("reindex");
    let clean = run_quality_gates(&clean_store, ws.path(), "comp-1").expect("gates clean");
    assert!(clean.passed, "expected recovery: {:?}", clean.violations);
}

#[test]
fn gates_secret_env_read_unsafe_forbid_and_production_loop_leak() {
    let ws = TempWorkspace::new("gates_security_rules");
    setup_clean_repo(&ws);
    let key = format!("{}{}", "AKIA", "99998888777766665555");
    let env_call = format!("std::env::var(\"{}\")", "LEAKED_ENV");

    // Crate without unsafe_code forbid + secret + unreviewed env read + production while leak
    ws.write_file(
        "crates/bad_crate/Cargo.toml",
        &minimal_manifest("bad_crate", "0.1.0"),
    );
    ws.write_file(
        "crates/bad_crate/src/lib.rs",
        &format!("pub fn f() {{ let _k = \"{key}\"; let _ = {env_call}; }}\n"),
    );
    // Crate with direct unsafe_code = "forbid" (passes even without workspace lints)
    let direct_toml = format!(
        "{}\n[lints.rust]\nunsafe_code = \"forbid\"\n",
        minimal_manifest("direct_crate", "0.1.0")
    );
    ws.write_file("crates/direct_crate/Cargo.toml", &direct_toml);
    ws.write_file("crates/direct_crate/src/lib.rs", "pub fn ok() {}\n");
    // Exempt prpl-constants env read
    ws.write_file(
        "crates/prpl-constants/Cargo.toml",
        &format!(
            "{}\n[lints]\nworkspace = true\n",
            minimal_manifest("prpl-constants", "0.1.0")
        ),
    );
    ws.write_file(
        "crates/prpl-constants/src/lib.rs",
        &format!("pub fn ok() {{ let _ = {env_call}; }}\n"),
    );
    // Production unbounded while loop leak in crates/
    ws.write_prpl(
        "crates/good/src/leak.prpl",
        "fn alloc(x: int): { v: int } { return { v: x } }\n\
         fn step(mut acc: int[], i: int): int { let r = alloc(i)\n acc[0] = r.v\n return r.v }\n\
         let mut buf = [0]\nlet mut i = 0\nfor i < 10 { let _ = step(mut buf, i)\n i = i + 1 }\n",
    );

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    let report = run_quality_gates(&store, ws.path(), "comp-1").expect("gates");
    assert!(!report.passed);
    assert!(report.violations.iter().any(|v| v.rule == "secret"));
    assert!(
        report
            .violations
            .iter()
            .any(|v| v.rule == "unreviewed_env_read" && v.subject.contains("bad_crate"))
    );
    assert!(
        !report
            .violations
            .iter()
            .any(|v| v.rule == "unreviewed_env_read" && v.subject.contains("prpl-constants"))
    );
    assert!(
        report
            .violations
            .iter()
            .any(|v| v.rule == "unsafe_forbid" && v.subject.contains("bad_crate"))
    );
    assert!(
        !report
            .violations
            .iter()
            .any(|v| v.rule == "unsafe_forbid" && v.subject.contains("direct_crate"))
    );
    assert!(
        report
            .violations
            .iter()
            .any(|v| v.rule == "loop_transitive_alloc_leak")
    );
}

#[test]
fn gates_vendor_exceptions_matching_and_digest_mismatch() {
    let ws = TempWorkspace::new("gates_vendor");
    setup_clean_repo(&ws);
    let big = "let x = 1;\n".repeat(1001);
    let rel_file = "crates/good/src/vendored_file.rs";
    let rel_dir_file = "crates/good/src/vendored_dir/sub.rs";
    ws.write_file(rel_file, &big);
    ws.write_file(rel_dir_file, &big);

    let file_sha = sha256_vendor_file(rel_file, big.as_bytes());
    let dir_sha = sha256_vendor_file(rel_dir_file, big.as_bytes());
    let ownership = format!(
        "[[complexity.vendor]]\nscope = \"{rel_file}\"\nsha256 = \"{file_sha}\"\n\n\
         [[complexity.vendor]]\npath = \"crates/good/src/vendored_dir\"\nsha256 = \"{dir_sha}\"\n"
    );
    ws.write_file(OWNERSHIP_TOML_REL, &ownership);

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    let ok = run_quality_gates(&store, ws.path(), "comp-1").expect("gates ok");
    assert!(
        ok.passed,
        "matching vendor digests should exempt files: {:?}",
        ok.violations
    );

    // Tamper with vendor file -> vendor_digest_mismatch AND max_file_lines
    ws.write_file(rel_file, &format!("{big}let y = 2;\n"));
    index_repo(&mut store, ws.path()).expect("reindex");
    let bad = run_quality_gates(&store, ws.path(), "comp-1").expect("gates mismatch");
    assert!(!bad.passed);
    assert!(
        bad.violations
            .iter()
            .any(|v| v.rule == "vendor_digest_mismatch" && v.subject == rel_file)
    );
    assert!(
        bad.violations
            .iter()
            .any(|v| v.rule == "max_file_lines" && v.subject == rel_file)
    );
}

#[test]
fn gates_return_err_when_schema_is_broken() {
    let ws = TempWorkspace::new("gates_broken_db");
    setup_clean_repo(&ws);
    let store = open_store(&ws);
    store
        .conn()
        .execute_batch("DROP TABLE incidence;")
        .expect("drop incidence");
    assert!(run_quality_gates(&store, ws.path(), "comp-1").is_err());
}
