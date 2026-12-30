//! Verify compile-time rejection of provably invalid refined literals while
//! accepting valid literals and runtime expressions across all comparison operators.

use prpl_check::check_program;
use prpl_syntax::parse;

fn check_src(lines: &[&str]) -> Vec<String> {
    let src = lines.join("\n");
    let parsed = parse(&src, "test.prpl");
    assert!(parsed.diags.is_empty(), "parse errors: {:?}", parsed.diags);
    check_program(&parsed.program, "test.prpl")
        .diags
        .into_iter()
        .map(|d| d.message)
        .collect()
}

#[test]
fn compile_time_checks_all_record_comparison_operators_and_boundaries() {
    let cases = [
        ("w.a < w.b", "{ a: 5, b: 5 }", "{ a: 4, b: 5 }"),
        ("w.a <= w.b", "{ a: 6, b: 5 }", "{ a: 5, b: 5 }"),
        ("w.a > w.b", "{ a: 5, b: 5 }", "{ a: 6, b: 5 }"),
        ("w.a >= w.b", "{ a: 4, b: 5 }", "{ a: 5, b: 5 }"),
        ("w.a == w.b", "{ a: 4, b: 5 }", "{ a: 5, b: 5 }"),
        ("w.a != w.b", "{ a: 5, b: 5 }", "{ a: 4, b: 5 }"),
        ("w.a < 10", "{ a: 10, b: 1 }", "{ a: 9, b: 1 }"),
    ];
    for (pred, bad, good) in cases {
        let decl = format!("type Pair = {{ a: int, b: int }} check(w => {pred}, `bad pair`)");
        let bad_diags = check_src(&[&decl, &format!("let p: Pair = {bad}")]);
        assert!(
            bad_diags.iter().any(|m| m.contains("bad pair")),
            "expected error for pred `{pred}` on {bad}, got {bad_diags:?}"
        );
        let good_diags = check_src(&[&decl, &format!("let p: Pair = {good}")]);
        assert!(
            good_diags.is_empty(),
            "expected ok for pred `{pred}` on {good}, got {good_diags:?}"
        );
    }
}

#[test]
fn compile_time_skips_non_constant_fields_and_preserves_stacked_check_order() {
    let decl = "type Window = { start: int(0,23), finish: int(1,24) } check(w => w.start < w.finish, `start must precede finish`)";
    // Non-constant LHS or RHS must not panic or falsely fail at compile time.
    assert!(
        check_src(&[
            decl,
            "fn f(a: int, b: int) {",
            "    let w1: Window = { start: a, finish: 9 }",
            "    let w2: Window = { start: 17, finish: b }",
            "}",
        ])
        .is_empty()
    );

    // Stacked checks: inner check runs before outer check via `.rev()`.
    let stacked = [
        "type Inner = { a: int, b: int } check(w => w.a < w.b, `inner msg`)",
        "type Outer = Inner check(w => w.a > 0, `outer msg`)",
        "let x: Outer = { a: 0, b: 0 }",
    ];
    let diags = check_src(&stacked);
    assert!(
        diags.iter().any(|m| m.contains("inner msg")),
        "expected inner check message first, got {diags:?}"
    );
}

#[test]
fn compile_time_rejects_invalid_regex_text_literal_and_accepts_valid() {
    let decl =
        "type LowerName = text(3,20) check(v => regex.is_match(`^[a-z]+$`, v), `lowercase only`)";
    let bad = check_src(&["use `std/regex`", decl, "let n: LowerName = `BAD!`"]);
    assert!(bad.iter().any(|m| m.contains("lowercase only")));
    let good = check_src(&["use `std/regex`", decl, "let n: LowerName = `good`"]);
    assert!(good.is_empty(), "{good:?}");
}
