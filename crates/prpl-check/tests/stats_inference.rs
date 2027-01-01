//! Typechecker parity tests for `std/stats` inference helpers.
use prpl_check::check_program_with_soundness;
use prpl_syntax::parse;

fn check(source: &str) -> Vec<prpl_diag::Diagnostic> {
    let parsed = parse(source, "stats_inference.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    check_program_with_soundness(&parsed.program, "stats_inference.prpl").diags
}

#[test]
fn stats_centered_cos_i8_accepts_int_lists_and_returns_float() {
    let src = include_str!("../../../assets/prpl/crates/prpl-check/stats_centered_cos_i8_ok.prpl");
    let diags = check(src);
    assert!(diags.is_empty(), "expected 0 diags, got: {diags:?}");
}

#[test]
fn stats_centered_cos_i8_rejects_float_lists_with_e005() {
    let src =
        include_str!("../../../assets/prpl/crates/prpl-check/stats_centered_cos_i8_float_err.prpl");
    let diags = check(src);
    assert!(
        diags.iter().any(|d| d.code == "E005"),
        "expected E005 for float[] args, got: {diags:?}"
    );
}

#[test]
fn stats_mahalanobis_diag_and_welford_return_typed_values() {
    let src = include_str!("../../../assets/prpl/crates/prpl-check/stats_mahalanobis_welford.prpl");
    let diags = check(src);
    assert!(diags.is_empty(), "expected 0 diags, got: {diags:?}");
}
