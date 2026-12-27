//! Check empty proof domains and unsupported expressions.
use prpl_backend_smt::{ValidationResult, verify_fn_contracts};
fn verdict(pre: &str, post: &str) -> Vec<ValidationResult> {
    let source = format!("@verify({pre}, {post})\nfn f(x: int): int {{ return x }}\n");
    let program = prpl_syntax::parse(&source, "identity.prpl").program;
    let checked = prpl_check::check_program(&program, "identity.prpl");
    let lowered = prpl_pir::lower_program(&program, &checked);
    verify_fn_contracts(&lowered.functions[0])
}

#[test]
fn empty_domain_cannot_prove_an_identity() {
    assert!(matches!(
        verdict("x < 0 && x >= 0", "result == x").as_slice(),
        [ValidationResult::Unsupported(_)]
    ));
    assert_eq!(
        verdict("x <= 0 && x >= 0", "result == x"),
        [ValidationResult::Proven]
    );
}

#[test]
fn unsupported_comparison_operands_are_reported_without_panics() {
    for post in ["abs(x) == result", "result == abs(x)"] {
        assert!(matches!(
            verdict("x > 0", post).as_slice(),
            [ValidationResult::Unsupported(_)]
        ));
    }
    assert_eq!(verdict("x > 0", "result == x"), [ValidationResult::Proven]);
}
