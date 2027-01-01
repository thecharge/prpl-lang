use super::*;

const FIXTURE_PQC: &str =
    include_str!("../../../../assets/prpl/mut_group_c/pqc_profile_cases.prpl");

#[test]
fn dotted_callee_and_deprecated_alg_literals() {
    let non_ident = Expr::Bool {
        value: true,
        line: 1,
    };
    assert!(dotted_callee_name(&non_ident).is_none());
    let bad_field = Expr::Field {
        value: Box::new(non_ident),
        field: "x".into(),
        line: 1,
        span: None,
    };
    assert!(dotted_callee_name(&bad_field).is_none());

    assert!(is_deprecated_alg_literal("P-256", "pqc-hybrid"));
    assert!(is_deprecated_alg_literal("ed25519", "pqc-hybrid"));
    assert!(!is_deprecated_alg_literal("sha-256", "pqc-hybrid"));
    assert!(is_deprecated_alg_literal("sha-256", "pqc-cnsa2"));
    assert!(is_deprecated_alg_literal("sha256", "pqc-cnsa2"));
    assert!(!is_deprecated_alg_literal("ml-kem-1024", "pqc-cnsa2"));
    assert!(is_valid_cli_profile("pqc-cnsa2"));
    assert!(!is_valid_cli_profile("unknown"));
}

#[test]
fn check_pqc_profile_distinguishes_hybrid_cnsa2_and_pqc_exceptions() {
    let parsed = prpl_syntax::parse(FIXTURE_PQC, "pqc_profile_cases.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);

    // Hybrid: flags ed25519_sign, x25519_dh, and `ed25519` arg as Warnings; does NOT flag
    // ed25519_mldsa87_sign, x25519_mlkem768_encap, sha256_hash, lms_sha256_192_sign, or `sha-256`.
    let hyb = check_cli_profile(&parsed.program, "pqc_profile_cases.prpl", "pqc-hybrid");
    assert_eq!(hyb.len(), 3, "hybrid diags: {hyb:?}");
    assert!(hyb.iter().all(|d| d.severity == Severity::Warning));

    // CNSA2: additionally flags sha256_hash and `sha-256` literal as Errors (total 5),
    // still exempting ed25519_mldsa87_sign, x25519_mlkem768_encap, and lms_sha256_192_sign.
    let cnsa = check_cli_profile(&parsed.program, "pqc_profile_cases.prpl", "pqc-cnsa2");
    assert_eq!(cnsa.len(), 5, "cnsa2 diags: {cnsa:?}");
    assert!(cnsa.iter().all(|d| d.severity == Severity::Error));
    assert!(cnsa.iter().any(|d| d.message.contains("SHA-256")));
    assert!(cnsa.iter().any(|d| d.message.contains("sha-256")));
}
