//! Section 20.6 & 20.8 soundness, lint, decorator, and transitive `@pure` assurance tests.

use prpl_check::lint::check_markers_and_lint;
use prpl_check::{check_compliance_and_security, check_program_with_soundness};
use prpl_pkg::ComplianceConfig;
use prpl_syntax::parse;

fn soundness_codes(src: &str) -> Vec<String> {
    let parsed = parse(src, "s20.prpl");
    assert!(parsed.diags.is_empty(), "parse errors: {:?}", parsed.diags);
    check_program_with_soundness(&parsed.program, "s20.prpl")
        .diags
        .into_iter()
        .map(|d| d.code)
        .collect()
}

fn lint_codes(src: &str) -> Vec<String> {
    let parsed = parse(src, "s20_lint.prpl");
    assert!(parsed.diags.is_empty(), "parse errors: {:?}", parsed.diags);
    check_markers_and_lint(&parsed.program, "s20_lint.prpl")
        .into_iter()
        .map(|d| d.code)
        .collect()
}

#[test]
fn crossed_argument_names_warn_in_nested_loops_and_expressions_with_negative_control() {
    let swapped_in_loop = concat!(
        "fn rect(width: int, height: int): int { return width * height }\n",
        "fn run(width: int, height: int): int {\n",
        "    let mut acc = 0\n",
        "    for i in 0..3 {\n",
        "        acc = acc + rect(height, width) + i\n",
        "    }\n",
        "    return acc\n",
        "}\n",
    );
    assert!(lint_codes(swapped_in_loop).iter().any(|c| c == "W003"));

    let ordered_ok = swapped_in_loop.replace("rect(height, width)", "rect(width, height)");
    assert!(!lint_codes(&ordered_ok).iter().any(|c| c == "W003"));
}

#[test]
fn discarded_fallible_expression_statement_emits_e006_and_recovers_when_handled() {
    let discarded = concat!(
        "fn load(): int or IoError { return 42 }\n",
        "fn main() {\n",
        "    load()\n",
        "}\n",
    );
    let codes = soundness_codes(discarded);
    assert!(
        codes.iter().any(|c| c == "E006"),
        "expected E006 for discarded fallible call, got: {codes:?}"
    );

    let handled = concat!(
        "fn load(): int or IoError { return 42 }\n",
        "fn main() {\n",
        "    let _ = load() or 0\n",
        "}\n",
    );
    assert!(
        soundness_codes(handled).is_empty(),
        "handled fallible call should pass cleanly"
    );
}

#[test]
fn scalar_range_aliases_enforce_boundaries_and_recover() {
    let bad_lo = "type Port = int(1, 65535)\nlet p: Port = 0\nprint(p)\n";
    assert!(
        soundness_codes(bad_lo).iter().any(|c| c == "E005"),
        "out-of-range Port = 0 must fail E005"
    );

    let bad_hi = "type Port = int(1, 65535)\nlet p: Port = 70000\nprint(p)\n";
    assert!(
        soundness_codes(bad_hi).iter().any(|c| c == "E005"),
        "out-of-range Port = 70000 must fail E005"
    );

    let ok_bounds =
        "type Port = int(1, 65535)\nlet a: Port = 1\nlet b: Port = 65535\nprint(a + b)\n";
    assert!(soundness_codes(ok_bounds).is_empty());
}

#[test]
fn decorators_on_exported_declarations_and_transitive_pure_enforcement() {
    let transitive_impure = concat!(
        "@pure\n",
        "export fn top(): int { return mid() }\n",
        "fn mid(): int { return leaf() }\n",
        "fn leaf(): int {\n",
        "    print(1)\n",
        "    return 1\n",
        "}\n",
    );
    assert!(
        lint_codes(transitive_impure).iter().any(|c| c == "E014"),
        "transitive @pure violation on export fn must emit E014"
    );

    let transitive_pure_ok = transitive_impure.replace("print(1)\n", "");
    assert!(lint_codes(&transitive_pure_ok).is_empty());

    let exported_hot_cold_conflict = "@hot\n@cold\nexport fn bad(): int { return 1 }\n";
    assert!(
        lint_codes(exported_hot_cold_conflict)
            .iter()
            .any(|c| c == "E014")
    );
}

#[test]
fn user_retry_decorator_is_preserved_while_builtin_retry_requires_idempotent() {
    let cfg = ComplianceConfig::default();
    let builtin_missing_idempotent = "@retry(3)\nfn flaky() { print(`x`) }\n";
    let parsed = parse(builtin_missing_idempotent, "retry_bad.prpl");
    let (_, diags) = check_compliance_and_security(&parsed.program, &cfg, "retry_bad.prpl");
    assert!(
        diags.iter().any(|d| d.code == "E021"),
        "builtin @retry without @idempotent must fail E021: {diags:?}"
    );

    let user_retry = concat!(
        "@decorator\n",
        "fn retry(f: fn(int): int): fn(int): int { return f }\n",
        "@retry\n",
        "fn inc(x: int): int { return x + 1 }\n",
    );
    let parsed_user = parse(user_retry, "retry_user.prpl");
    let (_, diags_user) =
        check_compliance_and_security(&parsed_user.program, &cfg, "retry_user.prpl");
    assert!(
        !diags_user.iter().any(|d| d.code == "E021"),
        "user @decorator retry must not trigger builtin E021: {diags_user:?}"
    );
}
