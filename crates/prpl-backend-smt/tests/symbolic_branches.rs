//! A proof must never discard part of a value at a control-flow join.
use prpl_backend_smt::{ProveOutcome, prove_program};

fn verify(body: &str) -> ProveOutcome {
    let source = format!("prove `branch` {{\nlet n: int = any()\n{body}\n}}");
    let parsed = prpl_syntax::parse(&source, "branch.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let mut outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 1);
    outcomes.pop().unwrap()
}

#[test]
fn bit_patterns_include_the_count_obligation() {
    assert!(verify("let x: u8 = 255\nassert((x << 1) == 254)").proved);
    assert!(verify("let x: i16 = -1\nassert((x >>> 15) == 1)").proved);
    assert!(!verify("let x: u8 = 0\nassert((x << 8) == 0)").proved);
    assert!(!verify("let x: i32 = 0\nassert((x >> 32) == 0)").proved);
    for test in [
        "(n & ~n) == 0",
        "(n | ~n) == -1",
        "(n xor n) == 0",
        "(-1 >> 63) == -1",
        "(-1 >>> 63) == 1",
    ] {
        assert!(verify(&format!("assert({test})")).proved, "{test}");
    }
    for count in ["64", "-1", "n"] {
        assert!(
            !verify(&format!("let x = 0 << {count}\nassert(x == 0)")).proved,
            "{count}"
        );
    }
}

#[test]
fn branch_shapes_must_match_before_the_solver_can_merge_values() {
    for (before, after, assertion) in [
        ("[1]", "[1, 2]", "len(x) == 1"),
        ("{ a: 1 }", "{ b: 2 }", "x.b == 2"),
        ("{ a: 1, b: 3 }", "{ a: 1 }", "x.a == 1"),
        ("1", "true", "x == x"),
        (r"`a`", r"`b`", r"x == `a`"),
    ] {
        let body = format!("let mut x = {before}\nif n > 0 {{ x = {after} }}\nassert({assertion})");
        let outcome = verify(&body);
        assert!(!outcome.proved, "{body}");
        assert_eq!(
            outcome.counterexample.unwrap(),
            "The solver cannot verify this expression.",
            "{body}"
        );
    }
    for body in [
        "let mut x = [1]\nif n > 0 { x = [2] }\nassert(len(x) == 1)",
        "let mut x = { a: 1 }\nif n > 0 { x = { a: 2 } }\nassert(x.a > 0)",
        "let mut x = `a`\nif n > 0 { x = `a` }\nassert(x == `a`)",
    ] {
        assert!(verify(body).proved, "{body}");
    }
}

#[test]
fn bounds_and_unsupported_arithmetic_keep_their_own_diagnostics() {
    for expression in ["2.0 ^ 3", "2 ^ 3.0", "2.0 ^ 3.0"] {
        let outcome = verify(&format!("assert({expression} == 8.0)"));
        assert_eq!(
            outcome.counterexample.unwrap(),
            "Floating-point powers cannot be verified with this solver."
        );
    }
    assert_eq!(
        verify("assert(`a` != 1)").counterexample.unwrap(),
        "The solver cannot verify this expression."
    );
    for x in ["0.5", "9.5"] {
        assert!(verify(&format!("let x: float(0.5, 9.5) = {x}\nassert(x == {x})")).proved);
    }
    assert!(!verify("let x: float(0.5, 9.5) = 10.0\nassert(x == 10.0)").proved);
    assert!(verify("assert(2 ^ 4 == 16)\nassert(0 ^ 64 == 0)\nassert((-1) ^ 65 == -1)").proved);
}
