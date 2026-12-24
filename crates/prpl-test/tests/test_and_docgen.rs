//! Integration tests for `prpl-test` (Tasks 5.6 & 5.7).

use prpl_syntax::ast::TypeExpr;
use prpl_test::{
    MockRegistry, SnapshotMode, TestRunConfig, TestTier, check_doc_drift, check_snapshot,
    generate_docs_from_source, run_mutation_suite, run_property_factory, run_test_source,
    run_type_fuzzer, testing_run, write_doc_bundle,
};
use prpl_vm::Value;
use std::fs;
use std::path::PathBuf;
use tempfile::tempdir;

#[test]
fn tiers_unit_io_block_and_e043_requirement() {
    let src = r"
@unit
test `unit blocks io` {
    let _ = read(`nope.csv`)
}

@integration
test `integration math` {
    assert(2 + 2 == 4, `math`)
}
";
    let cfg = TestRunConfig {
        require_all_tiers: true,
        ..TestRunConfig::default()
    };
    let rep = run_test_source("tiers.prpl", src, &cfg);
    assert_eq!(rep.unit_count, 1);
    assert_eq!(rep.integration_count, 1);
    assert_eq!(rep.e2e_count, 0);
    assert_eq!(rep.cases[0].tier, TestTier::Unit);
    assert!(!rep.cases[0].passed);
    assert_eq!(rep.cases[0].fault_code.as_deref(), Some("F007"));
    assert!(rep.cases[1].passed);
    assert!(rep.diagnostics.iter().any(|d| d.code == "E043"));
}

#[test]
fn table_tests_run_rows_and_reject_empty_cases_with_e042() {
    let src = r"
let cases = [
    { a: 2, b: 3, want: 5 },
    { a: 10, b: 20, want: 30 }
]

test `adds {c.a} + {c.b}` for c in cases {
    assert(c.a + c.b == c.want, `sum`)
}
";
    let rep = run_test_source("table.prpl", src, &TestRunConfig::default());
    assert!(rep.is_ok(), "unexpected errors: {:?}", rep.diagnostics);
    assert_eq!(rep.passed_count(), 2);

    let empty_src = r"
let cases = []
test `empty` for c in cases {
    assert(true, `never`)
}
";
    let empty_rep = run_test_source("empty.prpl", empty_src, &TestRunConfig::default());
    assert!(empty_rep.diagnostics.iter().any(|d| d.code == "E042"));
}

#[test]
fn seeded_property_factory_snapshots_mocks_and_testing_run() {
    let int_ty = TypeExpr::Named {
        path: vec!["int".to_owned()],
        args: Vec::new(),
    };
    let ok = run_property_factory(
        99,
        100,
        |rng| matches!(rng.any_for_type(&int_ty), Value::Int(n) if (-500..500).contains(&n)),
    );
    assert!(ok.is_ok());

    let dir = tempdir().unwrap();
    // Missing snapshot fails in CI mode
    assert!(check_snapshot(dir.path(), "greet", "hello", SnapshotMode::Ci).is_err());
    // Update writes snapshot
    assert!(check_snapshot(dir.path(), "greet", "hello", SnapshotMode::Update).is_ok());
    // Check passes on match and fails on drift
    assert!(check_snapshot(dir.path(), "greet", "hello", SnapshotMode::Check).is_ok());
    assert!(check_snapshot(dir.path(), "greet", "HELLO", SnapshotMode::Check).is_err());

    let mut mocks = MockRegistry::default();
    mocks.register("http.get", Value::Text("200 OK".to_owned()));
    assert_eq!(mocks.call_show("http.get").as_deref(), Some("200 OK"));

    let out = testing_run("print(1 + 2)", dir.path());
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, "3\n");
}

#[test]
fn coverage_gate_e040_and_mutation_e044_and_type_fuzzer() {
    let low_cov_src = r"
fn unused_helper(x: int): int {
    let a = x + 1
    let b = a + 2
    let c = b + 3
    return c
}
test `tiny` {
    assert(1 == 1, `ok`)
}
";
    let cfg = TestRunConfig {
        min_coverage_pct: Some(90),
        ..TestRunConfig::default()
    };
    let cov_rep = run_test_source("cov.prpl", low_cov_src, &cfg);
    assert!(cov_rep.diagnostics.iter().any(|d| d.code == "E040"));

    let mut_src = r"
fn add(a: int, b: int): int {
    return a + b
}
test `add works` {
    assert(add(2, 3) == 5, `sum`)
}
";
    let mrep = run_mutation_suite("mut.prpl", mut_src, &TestRunConfig::default());
    assert!(mrep.diagnostics.is_empty());
    assert!(!mrep.mutants.is_empty());
    assert_eq!(mrep.kill_score_pct(), 100);

    let bad_excl = "@mutate(``)\nfn f(): int {\n    return 1 + 2\n}\n";
    let bad_rep = run_mutation_suite("bad_mut.prpl", bad_excl, &TestRunConfig::default());
    assert!(bad_rep.diagnostics.iter().any(|d| d.code == "E044"));

    let ok_excl = "@mutate(`debug helper`)\nfn f(): int {\n    return 1 + 2\n}\n";
    let empty_rep = run_mutation_suite("ok_mut.prpl", ok_excl, &TestRunConfig::default());
    assert!(empty_rep.diagnostics.iter().any(|d| d.code == "E041"));
    let tested = format!("{ok_excl}test `f` {{ assert(f() == 3) }}\n");
    let ok_rep = run_mutation_suite("ok_mut.prpl", &tested, &TestRunConfig::default());
    assert!(ok_rep.diagnostics.is_empty());

    // Type-driven fuzzer catches F004 div by zero on iter 0 (x = 0)
    let buggy = "fn inv(x: int): int {\n    return div(100, x)\n}\n";
    let crashes = run_type_fuzzer("buggy.prpl", buggy, 7, 10);
    assert_eq!(crashes.len(), 1);
    assert_eq!(crashes[0].fault_code, "F004");
}

#[test]
fn docgen_enforces_e037_e038_e039_atomic_zero_write_and_one_byte_drift() {
    let dir = tempdir().unwrap();

    // E037: missing /// prose
    let no_prose = "@doc(`language/01-a`)\ntest `no prose` {\n    print(1)\n}\n";
    let e37 = generate_docs_from_source("a.prpl", no_prose, dir.path(), false).unwrap_err();
    assert!(e37.iter().any(|d| d.code == "E037"));

    // E038: >20 words in a single STE sentence
    let long_prose = "/// One two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty twentyone.\n\
@doc(`language/01-b`)\ntest `long` {\n    print(1)\n}\n";
    let e38 = generate_docs_from_source("b.prpl", long_prose, dir.path(), false).unwrap_err();
    assert!(e38.iter().any(|d| d.code == "E038"));

    // E039: duplicate / escaping target
    let bad_target = "/// Short note.\n@doc(`../escape`)\ntest `esc` {\n    print(1)\n}\n";
    let e39 = generate_docs_from_source("c.prpl", bad_target, dir.path(), false).unwrap_err();
    assert!(e39.iter().any(|d| d.code == "E039"));

    // Atomic zero-write-on-failure: failing test must NOT create any output files
    let failing =
        "/// Good doc.\n@doc(`language/01-fail`)\ntest `fails` {\n    assert(false, `boom`)\n}\n";
    assert!(generate_docs_from_source("fail.prpl", failing, dir.path(), false).is_err());
    assert!(fs::read_dir(dir.path()).unwrap().next().is_none());

    // Passing full bundle writes language/, internals/, kb.json, man/prpl.1 and detects 1-byte drift
    let good = r"
/// ## Basics
/// PRPL prints values clearly.
@doc(`language/01-basics`)
test `basics recipe` {
    print(`hi`)
}

/// ## PIR Core
/// PIR lowers typed functions cleanly.
@doc(`internals/01-pir`)
test `pir recipe` {
    print(`pir`)
}
";
    let bundle = generate_docs_from_source("good.prpl", good, dir.path(), false).unwrap();
    write_doc_bundle(&bundle, dir.path()).unwrap();
    assert!(check_doc_drift(&bundle, dir.path()).is_clean());
    assert!(dir.path().join("docs/language/01-basics.md").exists());
    assert!(dir.path().join("docs/language/index.md").exists());
    assert!(dir.path().join("docs/language/book.md").exists());
    assert!(dir.path().join("docs/internals/01-pir.md").exists());
    let index: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("docs/kb.json")).unwrap()).unwrap();
    assert_eq!(
        index[0]["summary"],
        "## Basics\nPRPL prints values clearly."
    );
    assert!(dir.path().join("man/prpl.1").exists());

    // Mutate 1 byte in generated doc -> drift check MUST fail
    let page = dir.path().join("docs/language/01-basics.md");
    let mut text = fs::read_to_string(&page).unwrap();
    text.push(' ');
    fs::write(&page, text).unwrap();
    let drift = check_doc_drift(&bundle, dir.path());
    assert!(!drift.is_clean());
    assert_eq!(
        drift.out_of_date,
        vec![PathBuf::from("docs/language/01-basics.md")]
    );
}

#[test]
fn docgen_matches_repo_readme_byte_for_byte() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let doc_test = repo_root.join("docs/readme_doc_test.prpl");
    let src = fs::read_to_string(&doc_test).unwrap();
    let bundle = generate_docs_from_source(
        "docs/readme_doc_test.prpl",
        &src,
        doc_test.parent().unwrap(),
        true,
    )
    .expect("readme doc tests should pass on prpl-vm");
    let drift = check_doc_drift(&bundle, &repo_root);
    assert!(
        drift.is_clean(),
        "README.md drifted from prpl-test docgen: {:?}",
        drift.out_of_date
    );
}

#[test]
fn docgen_snippets_include_referenced_decls_and_run_standalone() {
    let dir = tempdir().unwrap();
    let src = r"
type Point = {
    x: int
    y: int
}

enum Status {
    Ok(int)
    Err(text)
}

fn manhattan(p: Point): int {
    return p.x.abs + p.y.abs
}

fn unused_fn(): int {
    return 999
}

/// ## Standalone Recipes
/// Every rendered doc snippet includes referenced declarations automatically.
@doc(`language/01-standalone`)
test `point distance` {
    let p = { x: -3, y: 4 }
    let s = Status.Ok(manhattan(p))
    if s is Status.Ok(d) {
        assert(d == 7, `distance is 7`)
    } else {
        assert(false, `expected Ok`)
    }
    print(`dist={manhattan(p)}`)
}
";
    let bundle = generate_docs_from_source("standalone.prpl", src, dir.path(), false).unwrap();
    assert_eq!(bundle.entries.len(), 1);
    let recipe = &bundle.entries[0].recipe;
    assert!(
        recipe.contains("type Point"),
        "missing type Point:\n{recipe}"
    );
    assert!(
        recipe.contains("enum Status"),
        "missing enum Status:\n{recipe}"
    );
    assert!(
        recipe.contains("fn manhattan"),
        "missing fn manhattan:\n{recipe}"
    );
    assert!(
        !recipe.contains("unused_fn"),
        "unreferenced fn leaked:\n{recipe}"
    );

    // Verify the extracted recipe itself parses and passes standalone!
    let rep = run_test_source("extracted.prpl", recipe, &TestRunConfig::default());
    assert!(
        rep.is_ok(),
        "standalone recipe failed: {:?}",
        rep.diagnostics
    );
    assert_eq!(rep.passed_count(), 1);
}

#[test]
fn sibling_application_entry_is_not_a_test_hook() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("pkg.toml"),
        prpl_test_support::minimal_manifest("sample", "1.0.0"),
    )
    .unwrap();
    let app = r"
export fn main() { exit `application entry called` }
fn answer(): int { return 42 }
";
    fs::write(dir.path().join("app.prpl"), app).unwrap();
    let config = TestRunConfig {
        base_dir: dir.path().to_owned(),
        ..TestRunConfig::default()
    };
    let tests = r"test `calls only the helper` { assert(answer() == 42) }";
    let report = run_test_source("helper_test.prpl", tests, &config);
    assert_eq!(report.passed_count(), 1, "{report:?}");
    let parsed = prpl_syntax::parse(app, "app.prpl");
    let run = prpl_vm::run_program(&parsed.program, &prpl_vm::VmConfig::default());
    assert_eq!(
        run.exit_message.as_deref(),
        Some("application entry called")
    );
}
