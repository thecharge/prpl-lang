//! Integration tests for `prpl-backend-smt` (`Task 7.2`):
//! verifies `ver_prove.prpl`, `ver_prove_int256.prpl`, `06_proofs.prpl`,
//! `@bound(n)` loop unrolling, Float64 lowering, and ≤20-word counterexamples.

use prpl_backend_smt::{bv64_lit, format_counterexample, lower_program_proofs, prove_program};
use prpl_syntax::parse;
use std::fs;
use std::path::PathBuf;

fn proto_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../prototype/PRPL-Draft-6-E2E-v7/PRPL")
        .join(rel)
}

#[test]
fn ver_prove_conformance_matches_expected_proved_failed_and_f002_overflow() {
    let src = fs::read_to_string(proto_path("conformance/cases/ver_prove.prpl")).unwrap();
    let parsed = parse(&src, "ver_prove.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);

    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 3);

    // 1. clamp stays inside the limits -> PROVED
    assert_eq!(outcomes[0].name, "clamp stays inside the limits");
    assert!(outcomes[0].proved);
    assert!(outcomes[0].smt2.contains("(_ BitVec 64)"));

    // 2. clamp without the assumption -> FAILED with <=20-word Counterexample
    assert_eq!(outcomes[1].name, "clamp without the assumption");
    assert!(!outcomes[1].proved);
    let cx1 = outcomes[1].counterexample.as_deref().unwrap();
    assert!(cx1.starts_with("Counterexample:"));
    assert!(cx1.split_whitespace().count() <= 20, "too long: {cx1}");

    // 3. add can overflow -> FAILED with F002 whole-number overflow
    assert_eq!(outcomes[2].name, "add can overflow");
    assert!(!outcomes[2].proved);
    let cx2 = outcomes[2].counterexample.as_deref().unwrap();
    assert!(cx2.contains("whole-number overflow (F002)"));
    assert!(cx2.split_whitespace().count() <= 20, "too long: {cx2}");
}

#[test]
fn ver_prove_int256_and_example_06_proofs_are_proved() {
    for rel in [
        "conformance/cases/ver_prove_int256.prpl",
        "examples/06_proofs.prpl",
    ] {
        let src = fs::read_to_string(proto_path(rel)).unwrap();
        let parsed = parse(&src, rel);
        assert!(parsed.diags.is_empty(), "{rel}: {:?}", parsed.diags);
        let outcomes = prove_program(&parsed.program);
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].proved, "{rel} should prove cleanly");
        assert_eq!(outcomes[0].obligations, 2);
    }
}

#[test]
fn bound_unrolling_and_float64_smtlib2_lowering() {
    let src = r#"
fn half(x: float): float {
    return x / 2.0
}

@bound(16)
prove "bounded loop unrolls" {
    let x: float = any()
    for i in 0..4 {
        let _ = i
    }
    assert(half(x) == half(x))
}
"#;
    let parsed = parse(src, "fp.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let obs = lower_program_proofs(&parsed.program);
    assert_eq!(obs.len(), 1);
    assert_eq!(obs[0].unroll_bound, 16);
    assert!(obs[0].smt2.contains("QF_FPBV"));
    assert!(obs[0].smt2.contains("Float64"));
    assert!(obs[0].smt2.contains("@bound(16)"));
    assert_eq!(bv64_lit(-1), "#xffffffffffffffff");

    let msg = format_counterexample("range violated", &[("x", "5".to_owned())]);
    assert_eq!(msg, "Counterexample: range violated fails with x = 5.");
}
