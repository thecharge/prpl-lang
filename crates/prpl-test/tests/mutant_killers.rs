//! Targeted mutation-killing tests for `prpl-test` (`runner.rs`, `mutate.rs`, `docgen.rs`).

use prpl_syntax::ast::{Item, LimitBound, TypeExpr};
use prpl_syntax::parse;
use prpl_test::{
    MockRegistry, MutantRecord, MutationReport, SeededRng, TestRunConfig, TestTier,
    generate_docs_from_source, run_property_factory, run_test_source, run_type_fuzzer, testing_run,
    write_doc_bundle,
};
use prpl_vm::Value;
use std::fs;
use tempfile::tempdir;

#[test]
fn seeded_rng_exact_values_and_property_failure_and_mocks() {
    let mut r1 = SeededRng::new(42);
    let mut r2 = SeededRng::new(42);
    let v1 = r1.next_u64();
    let v2 = r1.next_u64();
    assert_eq!(v1, r2.next_u64());
    assert_eq!(v1, 6_255_019_084_209_693_600);
    assert_ne!(v1, v2);

    let mut r = SeededRng::new(7);
    let int_ty = TypeExpr::Named {
        path: vec!["int".to_owned()],
        args: Vec::new(),
    };
    let flt_ty = TypeExpr::Named {
        path: vec!["float".to_owned()],
        args: Vec::new(),
    };
    let bool_ty = TypeExpr::Named {
        path: vec!["bool".to_owned()],
        args: Vec::new(),
    };
    let txt_ty = TypeExpr::Named {
        path: vec!["text".to_owned()],
        args: Vec::new(),
    };
    let lim_ty = TypeExpr::Limits {
        base: Box::new(int_ty.clone()),
        lo: Some(LimitBound::Int(0)),
        hi: Some(LimitBound::Int(10)),
        message: None,
    };
    let rec_ty = match &parse("type R = { a: int, b: float }", "r.prpl")
        .program
        .items[0]
    {
        Item::TypeDecl(td) => td.ty.clone(),
        _ => unreachable!(),
    };

    assert!(matches!(r.any_for_type(&int_ty), Value::Int(n) if (-500..500).contains(&n)));
    assert!(
        matches!(r.any_for_type(&flt_ty), Value::Float(f) if (0.0..100.0).contains(&f) && f.fract() != 0.0)
    );
    assert!(matches!(r.any_for_type(&bool_ty), Value::Bool(_)));
    assert!(matches!(r.any_for_type(&txt_ty), Value::Text(s) if s.starts_with('s')));
    assert!(matches!(r.any_for_type(&lim_ty), Value::Int(_)));
    assert!(matches!(r.any_for_type(&rec_ty), Value::Record(m) if m.len() == 2));

    let failed = run_property_factory(5, 10, |rng| {
        let _ = rng.next_u64();
        false
    });
    assert_eq!(failed, Err((0, 5)));

    let mut mocks = MockRegistry::default();
    mocks.register("k", Value::Int(7));
    assert_eq!(mocks.call("k"), Some(&Value::Int(7)));

    let dir = tempdir().unwrap();
    fs::write(dir.path().join("note.txt"), "hello-dir").unwrap();
    let out = testing_run("let d = read(\"note.txt\")\nprint(d)", dir.path());
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, "hello-dir\n");
}

#[test]
fn all_three_tiers_coverage_boundary_and_base_dir_in_runner() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("f.txt"), "ok").unwrap();
    let src = r#"
@unit
test "u" {
    assert(true, "u")
}

@integration
test "i" {
    let d = read("f.txt")
    assert(is_ok(d), "read from base_dir")
}

@e2e
test "e" {
    assert(1 + 1 == 2, "e")
}
"#;
    let cfg = TestRunConfig {
        base_dir: dir.path().to_path_buf(),
        require_all_tiers: true,
        min_coverage_pct: Some(100),
        ..TestRunConfig::default()
    };
    let rep = run_test_source("all_tiers.prpl", src, &cfg);
    assert!(rep.is_ok(), "unexpected: {:?}", rep.diagnostics);
    assert_eq!(rep.unit_count, 1);
    assert_eq!(rep.integration_count, 1);
    assert_eq!(rep.e2e_count, 1);
    assert_eq!(rep.cases[2].tier, TestTier::E2e);
    assert_eq!(rep.coverage.percent, 100);
}

#[test]
fn mutation_score_and_type_fuzzer_all_types_and_limits() {
    let rep = MutationReport {
        mutants: vec![
            MutantRecord {
                id: 1,
                file: "a.prpl".to_owned(),
                line: 1,
                description: "a".to_owned(),
                killed: true,
            },
            MutantRecord {
                id: 2,
                file: "a.prpl".to_owned(),
                line: 2,
                description: "b".to_owned(),
                killed: false,
            },
        ],
        excluded: Vec::new(),
        diagnostics: Vec::new(),
    };
    assert_eq!(rep.kill_score_pct(), 50);

    // Exercise int (0, -1, 1, MAX, rand), float (0.0, -1.0, rand), bool, text ("", "hello", rand), Limits
    let multi_src = r#"
fn check_all(a: int, b: float, c: bool, d: text, e: int(0, 10)): int {
    assert(!(a != 0 && a != -1 && a != 1 && a != 9223372036854775807 && b > 0.0 && c == true && len(d) > 1 && e != 0), "reached iter>=4")
    return 0
}
"#;
    let crashes = run_type_fuzzer("multi.prpl", multi_src, 3, 12);
    assert_eq!(crashes.len(), 1);
    assert_eq!(crashes[0].fault_code, "F001");
    assert!(crashes[0].iteration >= 4);

    // Verify fuzz enforces forbid_io (F007) and max_steps (F006)
    let io_src = "fn touch(x: int): int {\n    let _ = read(\"x\")\n    return x\n}\n";
    let io_crashes = run_type_fuzzer("io.prpl", io_src, 1, 2);
    assert_eq!(io_crashes[0].fault_code, "F007");

    let spin_src = "fn spin(x: int): int {\n    for {}\n    return x\n}\n";
    let spin_crashes = run_type_fuzzer("spin.prpl", spin_src, 1, 2);
    assert_eq!(spin_crashes[0].fault_code, "F006");
}

#[test]
fn docgen_contents_exact_20_word_ste_and_all_e037_e039_paths() {
    let dir = tempdir().unwrap();

    // Blank-only /// prose -> E037
    let blank_prose = "///   \n@doc(\"language/blank\")\ntest \"blank\" {\n    print(1)\n}\n";
    let e37 = generate_docs_from_source("b.prpl", blank_prose, dir.path(), false).unwrap_err();
    assert!(e37.iter().any(|d| d.code == "E037"));

    // Duplicate target -> E039
    let dup = "/// Short one.\n@doc(\"language/d\")\ntest \"a\" {\n    print(1)\n}\n/// Short two.\n@doc(\"language/d\")\ntest \"b\" {\n    print(2)\n}\n";
    let e39_dup = generate_docs_from_source("d.prpl", dup, dir.path(), false).unwrap_err();
    assert!(e39_dup.iter().any(|d| d.code == "E039"));

    // Empty target -> E039
    let empty_t = "/// Short.\n@doc(\"\")\ntest \"e\" {\n    print(1)\n}\n";
    let e39_empty = generate_docs_from_source("e.prpl", empty_t, dir.path(), false).unwrap_err();
    assert!(e39_empty.iter().any(|d| d.code == "E039"));

    // Exactly 20 words passes + 2 language chapters generate Mermaid arrow `n0 --> n1` + README.md + man page
    let good = r#"
/// One two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty.
@doc("README.md")
test "readme intro" {
    print("intro")
}

/// ## Chapter One
/// First verified chapter.
@doc("language/01-one")
test "chapter one" {
    print("one")
}

/// ## Chapter Two
/// Second verified chapter.
@doc("language/02-two")
test "chapter two" {
    print("two")
}
"#;
    let bundle = generate_docs_from_source("book.prpl", good, dir.path(), false).unwrap();
    write_doc_bundle(&bundle, dir.path()).unwrap();

    let readme = fs::read_to_string(dir.path().join("README.md")).unwrap();
    assert!(readme.contains("readme intro"));
    let page1 = fs::read_to_string(dir.path().join("docs/language/01-one.md")).unwrap();
    assert!(page1.contains("Chapter One") && page1.contains("one"));
    let index = fs::read_to_string(dir.path().join("docs/language/index.md")).unwrap();
    assert!(index.contains("flowchart LR") && index.contains("n0 --> n1"));
    let man = fs::read_to_string(dir.path().join("man/prpl.1")).unwrap();
    assert!(man.contains(".TH PRPL 1"));
}
