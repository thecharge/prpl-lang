//! Integration tests for `SonarQube` Cognitive Complexity, Halstead, Maintainability Index,
//! SQALE Technical Debt (Task 15.9) and Pedantic Lints + `--fix` (Task 15.13).

use prpl_check::compliance::{analyze_program_quality, compute_sqale_debt};
use prpl_check::lint::{apply_lint_fixes, check_pedantic_lints};
use prpl_config::quality::QualityProfile;
use prpl_syntax::parse;

#[test]
#[allow(clippy::cognitive_complexity)]
fn cognitive_complexity_and_sqale() {
    let src = "
fn flat_branches(x: int): int {
    if x == 1 {
        return 10
    } else if x == 2 {
        return 20
    } else if x == 3 {
        return 30
    } else {
        return 40
    }
}

fn deeply_nested(a: bool, b: bool, c: bool, xs: int[]): int {
    let mut total = 0
    if a && b || c {
        for x in xs {
            if x > 0 {
                if x > 10 {
                    total += x
                }
            }
        }
    }
    return total
}

fn recursive_fact(n: int): int {
    if n <= 1 {
        return 1
    }
    return n * recursive_fact(n - 1)
}
";
    let parsed = parse(src, "metrics_ref.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let report = analyze_program_quality(&parsed.program, "metrics_ref.prpl");
    assert_eq!(report.functions.len(), 3);

    // 1. Flat if/else-if/else-if/else: Cognitive = 1 + 1 + 1 + 1 = 4, nesting = 1.
    let flat = &report.functions[0];
    assert_eq!(flat.name, "flat_branches");
    assert_eq!(flat.cognitive, 4, "flat if/else-if/else cognitive score");
    assert_eq!(flat.max_nesting, 1);

    // 2. Deeply nested:
    //    if (depth 0 -> +1) + `a && b` (+1) + `|| c` (+1)
    //    for (depth 1 -> +2)
    //    if (depth 2 -> +3)
    //    if (depth 3 -> +4)
    //    Total Cognitive = 1 + 2 + 2 + 3 + 4 = 12 (strictly higher than Cyclomatic!)
    let nested = &report.functions[1];
    assert_eq!(nested.name, "deeply_nested");
    assert_eq!(nested.cognitive, 12, "nested cognitive score");
    assert!(
        nested.cognitive > nested.cyclomatic,
        "nesting-weighted cognitive ({}) must exceed cyclomatic ({})",
        nested.cognitive,
        nested.cyclomatic
    );
    assert!(nested.halstead.volume > 0.0);
    assert!(nested.halstead.effort > 0.0);
    assert!((0.0..=100.0).contains(&nested.maintainability_index));

    // 3. Direct recursion adds +1 fundamental increment: if (+1) + recursion (+1) = 2.
    let rec = &report.functions[2];
    assert_eq!(rec.name, "recursive_fact");
    assert_eq!(rec.cognitive, 2);

    // 4. Clean code gets SQALE Rating A (<= 5% debt ratio).
    assert_eq!(report.sqale.rating, "A");

    // 5. Verify SQALE A..E rating bands deterministically.
    let mut bad_fn = nested.clone();
    bad_fn.remediation_minutes = 200;
    let sqale_e = compute_sqale_debt(&[bad_fn], 10, 0);
    assert_eq!(sqale_e.rating, "E");
    assert!(sqale_e.debt_ratio_pct > 50.0);
}

#[test]
fn pedantic_lints() {
    let src = "\
fn demo(flag: bool, x: int): int {
    let unused_val = 99
    if flag == true {
        return x + 0
    }
    if x == x {
        return x * 1
    }
    return x
}
";
    let parsed = parse(src, "pedantic.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let findings = check_pedantic_lints(
        &parsed.program,
        src,
        "pedantic.prpl",
        QualityProfile::Strict,
    );
    let codes: Vec<&str> = findings.iter().map(|f| f.code.as_str()).collect();
    assert!(codes.contains(&"P001"), "expected P001: {codes:?}");
    assert!(codes.contains(&"P002"), "expected P002: {codes:?}");
    assert!(codes.contains(&"P003"), "expected P003: {codes:?}");
    assert!(codes.contains(&"P005"), "expected P005: {codes:?}");

    // Apply machine-applicable `--fix` suggestions and verify fixed code still parses cleanly!
    let fixed = apply_lint_fixes(src, &findings);
    assert!(fixed.contains("let _unused_val = 99"));
    assert!(fixed.contains("if flag {"));
    assert!(fixed.contains("return x\n"));
    let reparsed = parse(&fixed, "pedantic.prpl");
    assert!(
        reparsed.diags.is_empty(),
        "fixed source must parse cleanly: {:?}",
        reparsed.diags
    );
}
