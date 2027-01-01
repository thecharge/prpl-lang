//! Mutation-killing tests for `lint` (pedantic lints P001-P006 and `apply_lint_fixes`).

use prpl_check::lint::{LintFix, PedanticFinding, apply_lint_fixes, check_pedantic_lints};
use prpl_config::quality::QualityProfile;
use prpl_syntax::parse;

const PEDANTIC_SRC: &str =
    include_str!("../../../assets/prpl/mut_group_b/check/pedantic_cases.prpl");

fn make_finding(line: usize, old_text: &str, new_text: &str) -> PedanticFinding {
    PedanticFinding {
        code: "P003".to_owned(),
        category: "performance".to_owned(),
        file: "t.prpl".to_owned(),
        line,
        message: "fix".to_owned(),
        fix: Some(LintFix {
            line,
            old_text: old_text.to_owned(),
            new_text: new_text.to_owned(),
            message: "apply".to_owned(),
        }),
    }
}

#[test]
fn apply_lint_fixes_line_bounds_and_trailing_newline() {
    // Trailing newline preserved when present, omitted when absent (kills L342, L356, L357).
    let with_nl = "alpha\nbeta\n";
    let fixed_nl = apply_lint_fixes(with_nl, &[make_finding(1, "alpha", "ALPHA")]);
    assert_eq!(fixed_nl, "ALPHA\nbeta\n");

    let leading_only_nl = "\nalpha\nbeta";
    let fixed_no_trailing = apply_lint_fixes(leading_only_nl, &[make_finding(3, "beta", "BETA")]);
    assert_eq!(fixed_no_trailing, "\nalpha\nBETA");

    // Line 1 (lower boundary) and last line (upper boundary) must apply (kills L346 `>`, L347 `<`).
    let two_lines = "first\nsecond";
    let applied_both = apply_lint_fixes(
        two_lines,
        &[
            make_finding(1, "first", "ONE"),
            make_finding(2, "second", "TWO"),
        ],
    );
    assert_eq!(applied_both, "ONE\nTWO");

    // Out-of-bounds line 0 and line len+1 must be ignored safely (kills L346/L347 `true`).
    let unchanged = apply_lint_fixes(
        two_lines,
        &[
            make_finding(0, "first", "BAD"),
            make_finding(3, "second", "BAD"),
        ],
    );
    assert_eq!(unchanged, two_lines);
}

#[test]
fn pedantic_unused_empty_if_and_profile_strict_bool_return() {
    let parsed = parse(PEDANTIC_SRC, "pedantic_cases.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);

    let strict = check_pedantic_lints(
        &parsed.program,
        PEDANTIC_SRC,
        "pedantic_cases.prpl",
        QualityProfile::Strict,
    );
    let standard = check_pedantic_lints(
        &parsed.program,
        PEDANTIC_SRC,
        "pedantic_cases.prpl",
        QualityProfile::Standard,
    );

    // P005: only `trailing_` is unused (NOT `_ignored`, `used_var`, `nested_used`).
    // Kills L376 (`false`, `ends_with`), L377 (`false`), L407, L409, L414, L416.
    let p005: Vec<_> = strict.iter().filter(|f| f.code == "P005").collect();
    assert_eq!(p005.len(), 1, "expected only trailing_ as P005: {p005:?}");
    assert!(p005[0].message.contains("trailing_"));

    // P004: exactly 1 empty `if` branch (kills L433 `true` / `false`).
    let p004: Vec<_> = strict.iter().filter(|f| f.code == "P004").collect();
    assert_eq!(p004.len(), 1, "expected exactly 1 P004: {p004:?}");

    // P006: emitted in Strict, suppressed in Standard (kills L443 `true` / `false`).
    assert_eq!(strict.iter().filter(|f| f.code == "P006").count(), 1);
    assert_eq!(standard.iter().filter(|f| f.code == "P006").count(), 0);
}

#[test]
fn pedantic_p001_p002_p003_exact_rules_and_fixes() {
    let parsed = parse(PEDANTIC_SRC, "pedantic_cases.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let findings = check_pedantic_lints(
        &parsed.program,
        PEDANTIC_SRC,
        "pedantic_cases.prpl",
        QualityProfile::Strict,
    );

    // P001: exactly the 4 redundant bool comparisons, NOT `flag && true`.
    // Kills L473 (`walk_expr`), L499, L503, L505 (both), L506.
    let p001: Vec<_> = findings.iter().filter(|f| f.code == "P001").collect();
    assert_eq!(p001.len(), 4, "expected 4 P001 findings: {p001:?}");
    let p001_fixes: Vec<(&str, &str)> = p001
        .iter()
        .map(|f| {
            let fix = f.fix.as_ref().expect("P001 fix");
            (fix.old_text.as_str(), fix.new_text.as_str())
        })
        .collect();
    assert_eq!(
        p001_fixes,
        vec![
            ("flag == true", "flag"),
            ("flag == false", "!flag"),
            ("flag != true", "!flag"),
            ("flag != false", "flag"),
        ]
    );

    // P002: ZERO findings (neither `x + x` nor `x == y` should trigger P002).
    // Kills L530 (`true`) and L533 (`true`).
    let p002: Vec<_> = findings.iter().filter(|f| f.code == "P002").collect();
    assert!(p002.is_empty(), "unexpected P002: {p002:?}");

    // P003: exactly `x + 0` and `x * 1`, NOT `x + 1`, `x * 0`, `x - 0`, `x / 1`.
    // Kills all 10 mutants on L546, both on L548, and L551 (`saturating_sub` -> `saturating_add`).
    let p003: Vec<_> = findings.iter().filter(|f| f.code == "P003").collect();
    assert_eq!(p003.len(), 2, "expected 2 P003 findings: {p003:?}");
    let p003_fixes: Vec<(&str, &str)> = p003
        .iter()
        .map(|f| {
            let fix = f.fix.as_ref().expect("P003 fix");
            (fix.old_text.as_str(), fix.new_text.as_str())
        })
        .collect();
    assert_eq!(p003_fixes, vec![("x + 0", "x"), ("x * 1", "x")]);
}
