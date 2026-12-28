//! Targeted mutation-killing tests for `prpl-test` (`runner.rs`, `mutate.rs`, `docgen.rs`).

use prpl_syntax::ast::{Item, LimitBound, TypeExpr};
use prpl_syntax::parse;
use prpl_test::{
    MockRegistry, MutantRecord, MutationReport, SeededRng, SnapshotMode, TestRunConfig, TestTier,
    generate_docs_from_source, run_kb_doc, run_mutation_suite, run_property_factory,
    run_test_source, run_type_fuzzer, testing_run, write_doc_bundle,
};
use prpl_vm::Value;
use std::fs;
use tempfile::tempdir;

#[test]
fn seeded_rng_exact_values_and_property_failure_and_mocks() {
    let mut r1 = SeededRng::new(42);
    let mut r2 = SeededRng::new(42);
    let (v1, v2, v3) = (r1.next_u64(), r1.next_u64(), r1.next_u64());
    assert_eq!((v1, v2, v3), (r2.next_u64(), r2.next_u64(), r2.next_u64()));
    assert_eq!(v1, 6_255_019_084_209_693_600);
    assert_ne!(v1, v2);
    assert_ne!(v2, v3);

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
    let out = testing_run("let d = read(`note.txt`)\nprint(d)", dir.path());
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, "hello-dir\n");
}

#[test]
fn seeded_rng_any_for_type_covers_primitives_limits_and_records() {
    let mut rng = SeededRng::new(7);
    let named = |name: &str| TypeExpr::Named {
        path: vec![name.to_owned()],
        args: Vec::new(),
    };
    let int_ty = named("int");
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
    let Value::Int(iv) = rng.any_for_type(&int_ty) else {
        panic!("expected int")
    };
    assert!((-500..500).contains(&iv));
    let Value::Float(fv) = rng.any_for_type(&named("float")) else {
        panic!("expected float")
    };
    assert!((0.0..100.0).contains(&fv) && fv.fract() != 0.0);
    assert!(matches!(rng.any_for_type(&named("bool")), Value::Bool(_)));
    let Value::Text(tv) = rng.any_for_type(&named("text")) else {
        panic!("expected text")
    };
    assert!(tv.starts_with('s'));
    assert!(matches!(rng.any_for_type(&lim_ty), Value::Int(_)));
    let Value::Record(rec) = rng.any_for_type(&rec_ty) else {
        panic!("expected record")
    };
    assert_eq!(rec.len(), 2);
}

#[test]
fn all_three_tiers_coverage_boundary_and_base_dir_in_runner() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("f.txt"), "ok").unwrap();
    let src = r"
@unit
test `u` {
    assert(true, `u`)
}

@integration
test `i` {
    let d = read(`f.txt`)
    assert(is_ok(d), `read from base_dir`)
}

@e2e
test `e` {
    assert(1 + 1 == 2, `e`)
}
";
    let cfg = TestRunConfig {
        base_dir: dir.path().to_path_buf(),
        require_all_tiers: true,
        min_coverage_pct: Some(100),
        ..TestRunConfig::default()
    };
    let no_data = run_test_source("all_tiers.prpl", src, &cfg);
    assert!(no_data.diagnostics.iter().any(|d| d.code == "E040"));
    let tested = format!(
        "fn works(): bool {{ return true }}\n{}",
        src.replace("assert(true", "assert(works()")
    );
    let rep = run_test_source("all_tiers.prpl", &tested, &cfg);
    assert_eq!(rep.coverage.total_lines, 1);
    assert_eq!(rep.coverage.covered_lines, 1);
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
        ..MutationReport::default()
    };
    assert_eq!(rep.kill_score_pct(), 50);
    let mut rep3 = rep.clone();
    rep3.mutants.push(MutantRecord {
        id: 3,
        file: "a.prpl".to_owned(),
        line: 3,
        description: "c".to_owned(),
        killed: true,
    });
    assert_eq!(rep3.kill_score_pct(), 66);

    // Exercise int (0, -1, 1, MAX, rand), float (0.0, -1.0, rand), bool, text ("", "hello", rand), Limits
    let multi_src = r"
fn check_all(a: int, b: float, c: bool, d: text, e: int(0, 10)): int {
    assert(!(a != 0 && a != -1 && a != 1 && a != 9223372036854775807 && b > 0.0 && c == true && len(d) > 1 && e != 0), `reached iter>=4`)
    return 0
}
";
    let crashes = run_type_fuzzer("multi.prpl", multi_src, 3, 12);
    assert_eq!(crashes.len(), 1);
    assert_eq!(crashes[0].fault_code, "F001");
    assert!(crashes[0].iteration >= 4);

    // Verify fuzz enforces forbid_io (F007) and max_steps (F006)
    let io_src = "fn touch(x: int): int {\n    let _ = read(`x`)\n    return x\n}\n";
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
    let blank_prose = "///   \n@doc(`language/blank`)\ntest `blank` {\n    print(1)\n}\n";
    let e37 = generate_docs_from_source("b.prpl", blank_prose, dir.path(), false).unwrap_err();
    assert!(e37.iter().any(|d| d.code == "E037"));

    // Duplicate target -> E039
    let dup = "/// Short one.\n@doc(`language/d`)\ntest `a` {\n    print(1)\n}\n/// Short two.\n@doc(`language/d`)\ntest `b` {\n    print(2)\n}\n";
    let e39_dup = generate_docs_from_source("d.prpl", dup, dir.path(), false).unwrap_err();
    assert!(e39_dup.iter().any(|d| d.code == "E039"));

    // Empty target -> E039
    let empty_t = "/// Short.\n@doc(``)\ntest `e` {\n    print(1)\n}\n";
    let e39_empty = generate_docs_from_source("e.prpl", empty_t, dir.path(), false).unwrap_err();
    assert!(e39_empty.iter().any(|d| d.code == "E039"));

    // Exactly 20 words passes. Both chapters must have working links in lesson order.
    let good = r"
/// One two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty.
@doc(`README.md`)
test `readme intro` {
    print(`intro`)
}

/// ## Chapter One
/// First verified chapter.
@doc(`language/01-one`)
test `chapter one` {
    print(`one`)
}

/// ## Chapter Two
/// Second verified chapter.
@doc(`language/02-two`)
test `chapter two` {
    print(`two`)
}
";
    let bundle = generate_docs_from_source("book.prpl", good, dir.path(), false).unwrap();
    write_doc_bundle(&bundle, dir.path()).unwrap();

    let readme = fs::read_to_string(dir.path().join("README.md")).unwrap();
    assert!(readme.contains("readme intro"));
    let page1 = fs::read_to_string(dir.path().join("docs/language/01-one.md")).unwrap();
    assert!(page1.contains("Chapter One") && page1.contains("one"));
    let index = fs::read_to_string(dir.path().join("docs/language/index.md")).unwrap();
    assert_eq!(
        index,
        "# PRPL Language Guide\n\n## Chapters\n\n- [chapter one](01-one.md).\n- [chapter two](02-two.md).\n"
    );
    assert!(dir.path().join("docs/language/02-two.md").is_file());
    let man = fs::read_to_string(dir.path().join("man/prpl.1")).unwrap();
    assert!(man.contains(".TH PRPL 1"));
}

#[test]
fn kb_doc_negative_diagnostics_cover_e037_e038_e039() {
    let dir = tempdir().unwrap();

    let missing = run_kb_doc("book.prpl", "", dir.path(), false);
    assert_eq!(missing.exit_code, 3);
    assert_eq!(missing.diagnostics[0].code, "E037");

    fs::write(dir.path().join("kb.toml"), "[book\nnot valid").unwrap();
    assert_eq!(
        run_kb_doc("book.prpl", "", dir.path(), false).diagnostics[0].code,
        "E037"
    );

    for bad_sec in [
        "01-", "a1-ok", "1a-ok", "01_ok", "01--ok", "01-ok-", "01-a--b", "01-Bad", "01-a_b",
    ] {
        fs::write(
            dir.path().join("kb.toml"),
            format!("[book]\ntitle = \"Guide\"\n[sections]\n\"{bad_sec}\" = \"Bad\"\n"),
        )
        .unwrap();
        let res = run_kb_doc("book.prpl", "", dir.path(), false);
        assert_eq!(res.exit_code, 3, "bad_sec={bad_sec}");
        assert_eq!(res.diagnostics[0].code, "E038", "bad_sec={bad_sec}");
    }

    fs::write(
        dir.path().join("kb.toml"),
        "[book]\ntitle = \"PRPL KB\"\n\n[sections]\n\"01-start\" = \"Start\"\n",
    )
    .unwrap();
    assert_eq!(
        run_kb_doc("book.prpl", "fn ( {", dir.path(), false).exit_code,
        3
    );
    for (src, code) in [
        (
            "/// # T\n@doc(`01-start/bad`)\ntest `t` {\n    print(1)\n}\n",
            "E038",
        ),
        (
            "/// # T\n@doc(`99-none/01-page`)\ntest `t` {\n    print(1)\n}\n",
            "E037",
        ),
        (
            "/// # A\n@doc(`01-start/01-a`)\ntest `a` {\n    print(1)\n}\n/// # B\n@doc(`01-start/01-a`)\ntest `b` {\n    print(2)\n}\n",
            "E038",
        ),
        (
            "/// # A\n@doc(`01-start`)\ntest `a` {\n    print(1)\n}\n",
            "E038",
        ),
        (
            "/// # A\n@doc(`01-start/01-a`)\ntest `a` {\n    print(1)\n}\n/// # B\n@doc(`01-start/01-b`)\ntest `b` {\n    print(2)\n}\n",
            "E038",
        ),
        (
            "@doc(`01-start/01-a`)\ntest `a` {\n    print(1)\n}\n",
            "E039",
        ),
        (
            "/// Plain line.\n@doc(`01-start/01-a`)\ntest `a` {\n    print(1)\n}\n",
            "E039",
        ),
        (
            "/// # Title\n/// One two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty twentyone.\n@doc(`01-start/01-a`)\ntest `a` {\n    print(1)\n}\n",
            "E039",
        ),
    ] {
        let out = run_kb_doc("book.prpl", src, dir.path(), false);
        assert_eq!(out.diagnostics[0].code, code, "src={src}");
    }

    let failing =
        "/// # Fail\n@doc(`01-start/01-a`)\ntest `fail` {\n    assert(false, `boom`)\n}\n";
    let fail_res = run_kb_doc("book.prpl", failing, dir.path(), false);
    assert_eq!(fail_res.exit_code, 1);
    assert!(!dir.path().join("docs/README.md").exists());
}

const KB_BOOK_SRC: &str = r"/// # First Page
/// Short `inline code` sentence one. Second sentence with twenty words one two three four five six seven eight nine ten eleven twelve thirteen.
/// ```
/// inside fence has many many many many many many many many many many many many many many many many many many many many words
/// ```
@doc(`01-start/01-first`)
test `first` {
    let p = ({ v: 3 } as Item) or { v: 0 }
    let mut y = bump(p.v)
    if y > 0 {
        y = y + 1
    } else {
        y = -y
    }
    let xs = [y, 2]
    let mut s = 0
    for n in xs {
        s = s + n
    }
    let d = read(`note.txt`) or `fallback`
    print(`{s} {d}`)
}

use `std/text`

type Item = {
    v: int
}

enum Kind {
    Fast
    Safe
}

fn bump(x: int): int {
    return x + 1
}

/// # Sub Page
/// Explains nested sub section.
@doc(`01-start/01-sub/01-child`)
test `child` {
    let k = Kind.Fast
    print(text.trim(`  hi  `))
    assert(k == Kind.Fast, `enum`)
}

/// # Second Section
/// Final chapter page.
@doc(`02-more/01-end`)
test `end` {
    print(`done`)
}

test `non_doc_helper_test` {
    assert(true, `ignored by doc`)
}
";

fn assert_contains_all(haystack: &str, needles: &[&str]) {
    for needle in needles {
        assert!(
            haystack.contains(needle),
            "missing `{needle}` in:\n{haystack}"
        );
    }
}

#[test]
fn kb_doc_full_generation_check_and_drift() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("kb.toml"),
        "[book]\ntitle = \"PRPL KB\"\n\n[sections]\n\"01-start\" = \"Start\"\n\"01-start/01-sub\" = \"Sub\"\n\"02-more\" = \"More\"\n",
    )
    .unwrap();
    fs::write(dir.path().join("note.txt"), "from-base-dir").unwrap();

    let ok = run_kb_doc("book.prpl", KB_BOOK_SRC, dir.path(), false);
    assert_eq!(
        ok.exit_code, 0,
        "stderr={} diags={:?}",
        ok.stderr, ok.diagnostics
    );
    assert!(ok.stdout.contains("Wrote 3 page(s)"));

    let readme = fs::read_to_string(dir.path().join("docs/index.md")).unwrap();
    assert_contains_all(
        &readme,
        &[
            "PRPL KB",
            "graph TD",
            "01-start/index.md",
            "02-more/index.md",
            "root[\"PRPL KB\"]",
            "root --> n_01_start[\"Start\"]",
            "n_01_start --> n_01_start_01_sub[\"Sub\"]",
        ],
    );
    let book_md = fs::read_to_string(dir.path().join("docs/book.md")).unwrap();
    assert_contains_all(&book_md, &["# PRPL KB", "Output:"]);

    let p1 = fs::read_to_string(dir.path().join("docs/01-start/01-first.md")).unwrap();
    assert_contains_all(
        &p1,
        &[
            "# First Page",
            "from-base-dir",
            "fn bump",
            "type Item",
            "Next:",
        ],
    );

    let p2 = fs::read_to_string(dir.path().join("docs/01-start/01-sub/01-child.md")).unwrap();
    assert_contains_all(
        &p2,
        &[
            "enum Kind",
            "Next:",
            "hi",
            "../../01-start/01-first.md",
            "../../02-more/01-end.md",
        ],
    );
    assert!(p2.contains("Back:") || p2.contains("Previous:"));

    let sub_idx = fs::read_to_string(dir.path().join("docs/01-start/index.md")).unwrap();
    assert_contains_all(
        &sub_idx,
        &["- [First Page](01-first.md)", "- [Sub](01-sub/index.md)"],
    );

    let kb_json = fs::read_to_string(dir.path().join("docs/kb.json")).unwrap();
    let parsed_kb: serde_json::Value = serde_json::from_str(&kb_json).unwrap();
    let fp = parsed_kb["pages"][0]["fingerprint"].as_str().unwrap();
    assert!(
        fp.len() == 12 && fp.bytes().all(|b| b.is_ascii_hexdigit()),
        "12-char hex SHA-256 fingerprint expected, got {fp}"
    );

    // `--check` passes when fresh, reports drift after 1-byte tamper
    let chk_ok = run_kb_doc("book.prpl", KB_BOOK_SRC, dir.path(), true);
    assert_eq!(chk_ok.exit_code, 0);
    assert!(chk_ok.stdout.contains("match"));

    fs::write(
        dir.path().join("docs/01-start/01-first.md"),
        format!("{p1} "),
    )
    .unwrap();
    let chk_bad = run_kb_doc("book.prpl", KB_BOOK_SRC, dir.path(), true);
    assert_eq!(chk_bad.exit_code, 1);
    assert!(chk_bad.stdout.contains("out of date: 01-start/01-first.md"));
}

#[test]
fn mutation_suite_covers_all_operators_exclusions_toml_and_sibling_files() {
    let dir = tempdir().unwrap();

    // Sibling implementation file with every binary op, bool, int, unit int, assign, if, for, call, index, unary, pipe, list, and exclusions
    let lib_src = r#"fn compute(a: int, b: int, flag: bool): int {
    let mut r = 0
    if a < b && a <= b && b > a && b >= a {
        r = a + b
    }
    if a == b || a != b {
        r = r - 1
    }
    let prod = a * 2
    let xs = [prod, r]
    let first = xs[0]
    let neg = -first
    let keep = flag && true && 1.0 / 1.0 == 1.0
    for i in 0..2 {
        r = r + i
    }
    // mutate: skip "intentional boundary constant"
    let offset = 7
    if keep {
        return r + offset + neg
    }
    return 0
}

@mutate_skip(`helper is logging only`)
fn ignored_fn(x: int): int {
    return x + 1
}
"#;
    fs::write(dir.path().join("calc.prpl"), lib_src).unwrap();

    let test_src = r"test `compute kills mutants` {
    assert(compute(2, 4, true) == 9, `base`)
    assert(compute(4, 2, false) == 0, `false branch`)
    assert(ignored_fn(5) == 6, `ignored`)
}
";
    fs::write(dir.path().join("calc_test.prpl"), test_src).unwrap();

    // Valid pkg.toml exclusion
    fs::write(
        dir.path().join("pkg.toml"),
        "name = \"calc\"\nversion = \"0.1.0\"\n\n[[mutation.exclude]]\nfile = \"calc.prpl\"\nline = 12\nreason = \"negation covered elsewhere\"\n",
    )
    .unwrap();

    let cfg = TestRunConfig {
        base_dir: dir.path().to_path_buf(),
        ..TestRunConfig::default()
    };
    let wrong = test_src.replace("== 9", "== 10");
    let failed = run_mutation_suite("calc_test.prpl", &wrong, &cfg);
    assert!(failed.diagnostics.iter().any(|d| d.code == "E041"));
    assert!(failed.mutants.is_empty());
    let rep = run_mutation_suite("calc_test.prpl", test_src, &cfg);
    assert!(rep.diagnostics.is_empty(), "diags={:?}", rep.diagnostics);
    assert!(rep.mutants.len() >= 15, "mutants={}", rep.mutants.len());
    assert!(rep.mutants.iter().any(|m| m.killed));
    assert!(rep.mutants.iter().any(|m| !m.killed));
    assert!(rep.excluded.len() >= 2, "excluded={:?}", rep.excluded);
    let descs: Vec<&str> = rep.mutants.iter().map(|m| m.description.as_str()).collect();
    for expected_op in [
        "<", "<=", ">", ">=", "==", "!=", "+", "-", "*", "/", "&&", "||",
    ] {
        assert!(
            descs.iter().any(|d| d.contains(expected_op)),
            "missing mutant for op {expected_op} in {descs:?}"
        );
    }

    // Empty reason in pkg.toml -> E044
    fs::write(
        dir.path().join("pkg.toml"),
        "name = \"calc\"\nversion = \"0.1.0\"\n\n[[mutation.exclude]]\nfile = \"calc.prpl\"\nline = 12\nreason = \"\"\n",
    )
    .unwrap();
    let bad_toml = run_mutation_suite("calc_test.prpl", test_src, &cfg);
    assert!(bad_toml.diagnostics.iter().any(|d| d.code == "E044"));

    // Type fuzzer with list parameter
    let list_fuzz = "fn sum_head(xs: list[int]): int {\n    assert(len(xs) >= 0, `ok`)\n    return len(xs)\n}\n";
    let list_crashes = run_type_fuzzer("lf.prpl", list_fuzz, 9, 4);
    assert!(list_crashes.is_empty());
}

#[test]
fn runner_any_expressions_snapshots_and_coverage_threshold_killers() {
    let dir = tempdir().unwrap();

    // Test `any()` detection across Let, Assign, If, Call, Record, List, Binary, Or, For
    let any_src = r"
fn helper(x: int): int {
    if x > 0 {
        return x
    } else {
        return 0
    }
}

test `uses any across forms` {
    let a = any()
    let mut b = 1
    b = any()
    let rec = { x: any() }
    let xs = [any()]
    let sum = (1 + any()) or 0
    if any() {
        let _ = helper(1)
    }
    for _ in 0..1 {
        let _ = helper(any())
    }
    assert(a == a && b == b && rec.x == rec.x && len(xs) == 1 && sum == sum, `ok`)
}
";
    let cfg = TestRunConfig {
        base_dir: dir.path().to_path_buf(),
        seed: 123,
        ..TestRunConfig::default()
    };
    let rep = run_test_source("any_forms.prpl", any_src, &cfg);
    assert!(
        rep.is_ok(),
        "diags={:?} cases={:?}",
        rep.diagnostics,
        rep.cases
    );

    // Coverage below threshold -> E040
    let cov_src = r"
fn branches(x: int): int {
    if x > 10 {
        let a = x + 1
        let b = a + 2
        return b
    }
    for i in 0..2 {
        let _ = i
    }
    return x
}

test `partial cov` {
    assert(branches(1) == 1, `low`)
}
";
    let cov_cfg = TestRunConfig {
        base_dir: dir.path().to_path_buf(),
        min_coverage_pct: Some(95),
        ..TestRunConfig::default()
    };
    let cov_rep = run_test_source("cov.prpl", cov_src, &cov_cfg);
    assert!(cov_rep.diagnostics.iter().any(|d| d.code == "E040"));
}

#[test]
fn runner_snapshots_update_and_ci() {
    let dir = tempdir().unwrap();

    // Snapshot Update -> Check -> Ci mismatch
    let snap_file = dir.path().join("snap.prpl");
    let snap_path = snap_file.to_str().unwrap();
    let snap_src = r"use `std/testing`

test `snap` {
    testing.snapshot(`line1\n\nline2`, `greeting`)
}
";
    let upd_cfg = TestRunConfig {
        base_dir: dir.path().to_path_buf(),
        source_file: Some(snap_file.clone()),
        snapshot_mode: SnapshotMode::Update,
        ..TestRunConfig::default()
    };
    let upd_rep = run_test_source(snap_path, snap_src, &upd_cfg);
    assert!(upd_rep.is_ok(), "upd={:?}", upd_rep.cases);
    assert!(dir.path().join("__snapshots__/snap.prpl.snap").exists());

    let ci_cfg = TestRunConfig {
        base_dir: dir.path().to_path_buf(),
        source_file: Some(snap_file.clone()),
        snapshot_mode: SnapshotMode::Ci,
        ..TestRunConfig::default()
    };
    let ci_ok = run_test_source(snap_path, snap_src, &ci_cfg);
    assert!(ci_ok.is_ok(), "ci_ok={:?}", ci_ok.cases);

    let snap_diff =
        "use `std/testing`\ntest `snap` {\n    testing.snapshot(`changed`, `greeting`)\n}\n";
    let ci_fail = run_test_source(snap_path, snap_diff, &ci_cfg);
    assert!(!ci_fail.is_ok());
}

#[test]
fn runner_any_detection_exact_runs_100_across_every_ast_form() {
    let dir = tempdir().unwrap();
    let src = r"
test `plain` {
    assert(1 == 1, `no any`)
}
test `in_let` {
    let x = any()
    assert(x == x, `ok`)
}
test `in_assign` {
    let mut x = 1
    x = any()
    assert(x == x, `ok`)
}
test `in_if` {
    if any() {
        assert(true, `t`)
    }
}
test `in_call` {
    assert(abs(any()) >= 0, `ok`)
}
test `in_record` {
    let r = { a: any() }
    assert(r.a == r.a, `ok`)
}
test `in_list` {
    let xs = [any()]
    assert(len(xs) == 1, `ok`)
}
test `in_bin` {
    let v = 1 + any()
    assert(v == v, `ok`)
}
test `in_or` {
    let v = (any()) or 0
    assert(v == v, `ok`)
}
test `in_for` {
    for _ in 0..1 {
        let _ = any()
    }
}
";
    let cfg = TestRunConfig {
        base_dir: dir.path().to_path_buf(),
        seed: 77,
        max_steps: Some(50_000),
        ..TestRunConfig::default()
    };
    let rep = run_test_source("any_exact.prpl", src, &cfg);
    assert!(rep.is_ok(), "cases={:?}", rep.cases);
    assert_eq!(rep.cases[0].runs, 1, "plain test must run once");
    for case in &rep.cases[1..] {
        assert_eq!(case.runs, 100, "test {} must run 100 times", case.name);
    }

    // Verify max_steps is forwarded to VM (500-iter loop passes at default 1M, fails at 50)
    let spin_cfg = TestRunConfig {
        base_dir: dir.path().to_path_buf(),
        max_steps: Some(50),
        ..TestRunConfig::default()
    };
    let spin_rep = run_test_source(
        "spin.prpl",
        "test `spin` {\n    let mut s = 0\n    for i in 0..500 {\n        s = s + i\n    }\n    assert(s > 0, `ok`)\n}\n",
        &spin_cfg,
    );
    assert_eq!(spin_rep.cases[0].fault_code.as_deref(), Some("F006"));
}

#[test]
fn runner_vm_config_forwarding_and_table_coverage() {
    let dir = tempdir().unwrap();

    // 1. Missing snapshot fails under SnapshotMode::Ci, passes and updates under SnapshotMode::Update
    let snap_f = dir.path().join("s2.prpl");
    let snap_s = snap_f.to_str().unwrap();
    let s_src = "use `std/testing`\ntest `my_snap` {\n    testing.snapshot(`a\\n\\nb`, `k1`)\n}\n";
    let ci_missing = run_test_source(
        snap_s,
        s_src,
        &TestRunConfig {
            base_dir: dir.path().to_path_buf(),
            source_file: Some(snap_f.clone()),
            snapshot_mode: SnapshotMode::Ci,
            ..TestRunConfig::default()
        },
    );
    assert!(!ci_missing.is_ok());
    assert!(
        ci_missing.cases[0]
            .error
            .as_deref()
            .unwrap_or("")
            .contains("my_snap / k1")
    );
    assert!(
        run_test_source(
            snap_s,
            s_src,
            &TestRunConfig {
                base_dir: dir.path().to_path_buf(),
                source_file: Some(snap_f.clone()),
                snapshot_mode: SnapshotMode::Update,
                ..TestRunConfig::default()
            }
        )
        .is_ok()
    );
    let s_src2 = "use `std/testing`\ntest `my_snap` {\n    testing.snapshot(`changed`, `k1`)\n    testing.snapshot(`v2`, `k2`)\n}\n";
    assert!(
        run_test_source(
            snap_s,
            s_src2,
            &TestRunConfig {
                base_dir: dir.path().to_path_buf(),
                source_file: Some(snap_f.clone()),
                snapshot_mode: SnapshotMode::Update,
                ..TestRunConfig::default()
            }
        )
        .is_ok()
    );

    // 2. Seed forwarding produces distinct deterministic outputs
    let seed_src = "type N = { v: int }\ntest `seeded` {\n    let x: N = { ...any() }\n    print(`{x.v}`)\n}\n";
    let r1 = run_test_source(
        "s.prpl",
        seed_src,
        &TestRunConfig {
            base_dir: dir.path().to_path_buf(),
            seed: 1,
            ..TestRunConfig::default()
        },
    );
    let r2 = run_test_source(
        "s.prpl",
        seed_src,
        &TestRunConfig {
            base_dir: dir.path().to_path_buf(),
            seed: 9999,
            ..TestRunConfig::default()
        },
    );
    assert_ne!(r1.cases[0].stdout, r2.cases[0].stdout);
}

#[test]
fn runner_e2e_tier_table_names_pkg_coverage_and_kb_single_page() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("sub")).unwrap();
    fs::write(dir.path().join("sub/child.prpl"), "print(`ok`)\n").unwrap();
    fs::write(
        dir.path().join("pkg.toml"),
        prpl_test_support::minimal_manifest("covpkg", "0.1.0"),
    )
    .unwrap();
    fs::write(
        dir.path().join("lib.prpl"),
        "fn work(n: int): int {\n    let mut s = 0\n    for i in 0..n {\n        s = s + i\n    }\n    return s\n}\n",
    )
    .unwrap();
    let e2e_src = r"use `std/testing`
let cases = [{ name: `alpha`, n: 3 }, { name: `beta`, n: 4 }]
test `row {c.name}` for c in cases {
    assert(work(c.n) >= 3, `ok`)
}
@e2e
test `runs_child` {
    let r = testing.run(`sub/child.prpl`, {})
    assert(r.exit == 0, `ok`)
}
";
    let measure = || {
        run_test_source(
            dir.path().join("lib_test.prpl").to_str().unwrap(),
            e2e_src,
            &TestRunConfig {
                base_dir: dir.path().to_path_buf(),
                source_file: Some(dir.path().join("lib_test.prpl")),
                min_coverage_pct: Some(80),
                ..TestRunConfig::default()
            },
        )
    };
    let e2e_rep = measure();
    assert!(
        e2e_rep.cases.iter().all(|c| c.passed),
        "e2e={:?}",
        e2e_rep.cases
    );
    assert_eq!(e2e_rep.cases[0].name, "row alpha");
    assert_eq!(e2e_rep.cases[1].name, "row beta");
    assert_eq!(e2e_rep.coverage.total_lines, 4);
    assert_eq!(e2e_rep.coverage.covered_lines, 4);
    assert!(e2e_rep.is_ok());
    fs::write(
        dir.path().join("unused.prpl"),
        "fn unused(): int {\n    let x = 1\n    return x\n}\n",
    )
    .unwrap();
    let missed = measure();
    assert_eq!(missed.coverage.covered_lines, 4);
    assert_eq!(missed.coverage.total_lines, 6);
    assert_eq!(missed.coverage.missed_by_file["unused.prpl"], [2, 3]);
    assert!(missed.diagnostics.iter().any(|d| d.code == "E040"));
}

#[test]
fn kb_doc_single_page_exact_20_word_and_helper_forms() {
    let kb_dir = tempdir().unwrap();
    fs::write(
        kb_dir.path().join("kb.toml"),
        "[book]\ntitle = \"Solo\"\n\n[sections]\n\"01-one\" = \"One\"\n",
    )
    .unwrap();
    let solo_src = r"fn h_assign(): int {
    return 1
}
fn h_if(): bool {
    return true
}
fn h_bin(): int {
    return 2
}
fn h_list(): int {
    return 3
}
fn h_for(): int {
    return 4
}
/// # Solo Page
/// One two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty.
@doc(`01-one/01-solo`)
test `solo` {
    let mut a = 0
    a = h_assign()
    if h_if() {
        let xs = [h_list()]
        let b = a + h_bin() + xs[0]
        for i in 0..1 {
            let _ = h_for() + i + b
        }
    }
    print(`solo`)
}
";
    let solo = run_kb_doc("solo.prpl", solo_src, kb_dir.path(), false);
    assert_eq!(solo.exit_code, 0, "diags={:?}", solo.diagnostics);
    let idx = fs::read_to_string(kb_dir.path().join("docs/index.md")).unwrap();
    assert!(idx.contains("This book has 1 page."));
    let pg = fs::read_to_string(kb_dir.path().join("docs/01-one/01-solo.md")).unwrap();
    for h in ["h_assign", "h_if", "h_bin", "h_list", "h_for"] {
        assert!(pg.contains(h), "missing helper {h} in:\n{pg}");
    }
}

#[test]
fn fuzzer_edge_inputs_exact_cov_pct_and_mutated_files_killers() {
    // Kill fuzz_arg_literal edge arms: int (-1, 1, MAX), float (0.0, -1.0), text ("", "hello"), list
    for (sig, cond) in [
        ("x: int", "x != -1"),
        ("x: int", "x != 1"),
        ("x: int", "x != 9223372036854775807"),
        ("x: float", "x != 0.0"),
        ("x: float", "x != -1.5"),
        ("x: text", "x != ``"),
        ("x: text", "x != `a`"),
        ("x: list[int]", "len(x) != 0"),
    ] {
        let src = format!("fn f({sig}): int {{\n    assert({cond}, `hit`)\n    return 0\n}}\n");
        let crashes = run_type_fuzzer("edge.prpl", &src, 5, 6);
        assert_eq!(crashes.len(), 1, "expected crash for {sig} / {cond}");
    }

    // Kill enforce_tier_and_coverage `cov * 100 / total` (`*` vs `+` or `/`) at exact 50% boundary
    let half_src = "fn half(b: bool): int {\n    if b {\n        let x = 1\n        return x\n    }\n    return 0\n}\ntest `h` {\n    assert(half(false) == 0, `ok`)\n}\n";
    let half_rep = run_test_source(
        "half.prpl",
        half_src,
        &TestRunConfig {
            min_coverage_pct: Some(50),
            ..TestRunConfig::default()
        },
    );
    assert!(half_rep.is_ok(), "half_rep={:?}", half_rep.diagnostics);
    assert_eq!(half_rep.coverage.percent, 50);

    // Kill mutated_files forwarding in run_single_test
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("pkg.toml"),
        prpl_test_support::minimal_manifest("mp", "0.1.0"),
    )
    .unwrap();
    fs::write(
        dir.path().join("m.prpl"),
        "fn val(): int {\n    return 1\n}\n",
    )
    .unwrap();
    let mut mutated = std::collections::BTreeMap::new();
    mutated.insert(
        "m.prpl".to_owned(),
        "fn val(): int {\n    return 2\n}\n".to_owned(),
    );
    let mut_rep = run_test_source(
        "m_test.prpl",
        "test `v` {\n    assert(val() == 2, `mutated`)\n}\n",
        &TestRunConfig {
            base_dir: dir.path().to_path_buf(),
            mutated_files: mutated,
            ..TestRunConfig::default()
        },
    );
    assert!(mut_rep.is_ok(), "mut_rep={:?}", mut_rep.cases);
}
