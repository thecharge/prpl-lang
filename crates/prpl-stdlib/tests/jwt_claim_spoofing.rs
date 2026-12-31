//! Security regression tests for JWT claim and header parsing in `prpl-stdlib`.
//!
//! Ensures string values and nested objects cannot spoof top-level `"exp"` or `"alg"`
//! claims during `jwt_eddsa_verify`.

use prpl_stdlib::pure_modules::jwt_paseto::{
    ed25519_pubkey, jwt_eddsa_sign, jwt_eddsa_sign_with_header, jwt_eddsa_verify,
};

#[test]
fn spoofed_exp_inside_string_claim_does_not_bypass_expiration() {
    let seed = [0x42u8; 32];
    let pk = ed25519_pubkey(&seed);

    let payload = r#"{"sub":"\"exp\":9999999999","exp":1}"#;
    let token = jwt_eddsa_sign(payload, &seed);

    let err = jwt_eddsa_verify(&token, &pk, 1_000)
        .expect_err("expired JWT with spoofed exp in string claim must be rejected");
    assert_eq!(err, prpl_diag::stdlib::JWT_TOKEN_EXPIRED);
}

#[test]
fn spoofed_exp_inside_nested_object_does_not_bypass_expiration() {
    let seed = [0x43u8; 32];
    let pk = ed25519_pubkey(&seed);

    let payload = r#"{"meta":{"exp":9999999999},"exp":1}"#;
    let token = jwt_eddsa_sign(payload, &seed);

    let err = jwt_eddsa_verify(&token, &pk, 1_000)
        .expect_err("expired JWT with spoofed exp in nested object must be rejected");
    assert_eq!(err, prpl_diag::stdlib::JWT_TOKEN_EXPIRED);
}

#[test]
fn spoofed_alg_inside_header_string_does_not_bypass_alg_check() {
    let seed = [0x44u8; 32];
    let pk = ed25519_pubkey(&seed);

    let header = r#"{"note":"\"alg\":\"EdDSA\"","alg":"none"}"#;
    let token = jwt_eddsa_sign_with_header(header, r#"{"sub":"mallory"}"#, &seed);

    let err = jwt_eddsa_verify(&token, &pk, 0)
        .expect_err("JWT with spoofed alg inside another header string must be rejected");
    assert_eq!(err, prpl_diag::stdlib::JWT_UNSUPPORTED_ALG);
}
