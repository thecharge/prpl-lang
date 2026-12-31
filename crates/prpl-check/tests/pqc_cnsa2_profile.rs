//! Integration tests for `[security] crypto_profile = "pqc-hybrid" | "pqc-cnsa2"` (Task 11.17).

use prpl_check::check_compliance_and_security;
use prpl_diag::Severity;
use prpl_pkg::{ComplianceConfig, load_manifest};
use prpl_syntax::parse;

fn check_with_manifest_profile(profile: &str, lines: &[&str]) -> Vec<prpl_diag::Diagnostic> {
    let dir = tempfile::tempdir().expect("tempdir");
    let manifest_lines = [
        "[package]".to_owned(),
        "name = \"pqc_test\"".to_owned(),
        "version = \"0.1.0\"".to_owned(),
        "[security]".to_owned(),
        format!("crypto_profile = \"{profile}\""),
    ];
    std::fs::write(
        dir.path().join("pkg.toml"),
        manifest_lines.join("\n") + "\n",
    )
    .expect("write pkg.toml");
    let manifest = load_manifest(dir.path()).expect("manifest parses");
    assert_eq!(manifest.security.crypto_profile.as_deref(), Some(profile));

    let code = lines.join("\n") + "\n";
    let src_path = dir.path().join("main.prpl");
    std::fs::write(&src_path, &code).expect("write main.prpl");
    let label = src_path.to_string_lossy().to_string();
    let parsed = parse(&code, &label);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let (_, diags) =
        check_compliance_and_security(&parsed.program, &ComplianceConfig::default(), &label);
    diags
}

#[test]
fn pqc_cnsa2_fails_closed_on_standalone_ed25519_x25519_p256_and_dh() {
    let diags = check_with_manifest_profile(
        "pqc-cnsa2",
        &[
            "use `std/crypto`",
            "fn main(): int {",
            "    let kp = crypto.ed25519_keygen() or { pk: ``, sk: `` }",
            "    let xk = crypto.x25519_keygen() or { pk: ``, sk: `` }",
            "    let alg = crypto.hash(`p-256`)",
            "    let dh = crypto.hash(`ffdhe2048`)",
            "    return 0",
            "}",
        ],
    );
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error && d.code == prpl_diag::code::E036)
        .collect();
    assert!(
        errors.len() >= 4,
        "expected >= 4 E036 errors under pqc-cnsa2, got: {diags:?}"
    );
}

#[test]
fn pqc_cnsa2_passes_mlkem1024_mldsa87_slh256f_and_lms() {
    let diags = check_with_manifest_profile(
        "pqc-cnsa2",
        &[
            "use `std/pqc`",
            "fn main(): int {",
            "    let k = pqc.mlkem1024_keygen(`00`, `11`) or { ek: ``, dk: `` }",
            "    let d = pqc.mldsa87_keygen(`22`) or { pk: ``, sk: `` }",
            "    let s = pqc.slh_dsa_256f_keygen(`01`, `02`, `03`) or { pk: ``, sk: `` }",
            "    let ok = pqc.lms_sha256_192_verify(`aa`, `msg`, `bb`) or false",
            "    return 0",
            "}",
        ],
    );
    assert!(
        diags.is_empty(),
        "CNSA 2.0 primitives must pass cleanly under pqc-cnsa2, got: {diags:?}"
    );
}

#[test]
fn pqc_hybrid_warns_on_standalone_ed25519_and_passes_hybrid_kem() {
    let diags = check_with_manifest_profile(
        "pqc-hybrid",
        &[
            "use `std/crypto`",
            "use `std/pqc`",
            "fn main(): int {",
            "    let kp = crypto.ed25519_keygen() or { pk: ``, sk: `` }",
            "    let hk = pqc.x25519_mlkem768_keygen(`00`, `11`, `22`) or { ek: ``, dk: `` }",
            "    return 0",
            "}",
        ],
    );
    assert!(
        diags.iter().all(|d| d.severity == Severity::Warning),
        "pqc-hybrid should emit warnings (not errors) for standalone Ed25519, got: {diags:?}"
    );
    assert_eq!(
        diags.len(),
        1,
        "expected exactly 1 deprecation warning for Ed25519: {diags:?}"
    );
    assert!(diags[0].message.contains("Ed25519"));
}
