//! Tests for `prpl-release-v3` hybrid `Ed25519 + ML-DSA-87`, pure `ML-DSA-87`,
//! and NIST SP 800-208 `LMS-SHA256/192` package artifact signature verification (Task 11.15).

use prpl_pkg::fetch::{verify_release_signature, verify_release_signature_with_hmac_key};
use prpl_stdlib::crypto::{hmac_sha256_hex, to_hex};
use prpl_stdlib::pure_modules::crypto_ext::{ed25519_public_from_seed, ed25519_sign};
use prpl_stdlib::pure_modules::pqc_lattice::{
    lms_sha256_192_keygen, lms_sha256_192_sign, mldsa87_keygen, mldsa87_sign_ctx,
};
use sha2::{Digest, Sha256};

const RELEASE_V3_CTX: &[u8] = b"prpl-release-v3";

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    to_hex(&h.finalize())
}

fn payload_v3(
    name: &str,
    ver: &str,
    archive_sha: &str,
    tree_sha: &str,
    api_sha: &str,
    sbom_sha: &str,
) -> String {
    format!(
        "prpl-release-v3\narchive_sha256={archive_sha}\nname={name}\nversion={ver}\ntree_sha256={tree_sha}\napi_sha256={api_sha}\nsbom_sha256={sbom_sha}\n"
    )
}

fn flip_first_hex_char(s: &str) -> String {
    format!("{}{}", if s.starts_with('0') { "1" } else { "0" }, &s[1..])
}

#[test]
fn dual_ed25519_mldsa87_valid_and_tamper_fails_closed() {
    let archive = b"prpl-release-v3-archive-payload";
    let archive_sha = sha256_hex(archive);
    let ed_seed = [0x21u8; 32];
    let ed_pk_hex = to_hex(&ed25519_public_from_seed(&ed_seed));
    let (mldsa_pub, mldsa_sec) = mldsa87_keygen(&[0x31u8; 32]);
    let (tree_sha, api_sha, sbom_sha) =
        (sha256_hex(b"tree"), sha256_hex(b"api"), sha256_hex(b"sbom"));
    let payload = payload_v3(
        "cnsa-pkg",
        "1.0.0",
        &archive_sha,
        &tree_sha,
        &api_sha,
        &sbom_sha,
    );
    let ed_sig = ed25519_sign(&ed_seed, payload.as_bytes());
    let pq_sig = mldsa87_sign_ctx(&mldsa_sec, payload.as_bytes(), RELEASE_V3_CTX).expect("mldsa87");

    let doc = serde_json::json!({
        "format_version": "prpl-release-v3",
        "name": "cnsa-pkg",
        "version": "1.0.0",
        "archive_sha256": archive_sha,
        "tree_sha256": tree_sha,
        "api_sha256": api_sha,
        "sbom_sha256": sbom_sha,
        "payload_sha256": sha256_hex(payload.as_bytes()),
        "algorithm": "ed25519+mldsa87",
        "public_key": ed_pk_hex,
        "signature": to_hex(&ed_sig),
        "pqc_algorithm": "ml-dsa-87",
        "pqc_public_key": to_hex(&mldsa_pub),
        "pqc_signature": to_hex(&pq_sig),
        "signed_by": "release-bot@prpl",
    });

    let trusted = std::slice::from_ref(&ed_pk_hex);
    let verified = verify_release_signature(
        "cnsa-pkg",
        "1.0.0",
        archive,
        serde_json::to_vec(&doc).unwrap().as_slice(),
        Some(trusted),
        true,
    )
    .expect("valid dual signature must pass");
    assert_eq!(
        verified.provenance,
        "prpl-release-v3:ed25519+mldsa87:release-bot@prpl"
    );

    let mut doc_ed = doc.clone();
    doc_ed["signature"] =
        serde_json::Value::String(flip_first_hex_char(doc_ed["signature"].as_str().unwrap()));
    let err_ed = verify_release_signature(
        "cnsa-pkg",
        "1.0.0",
        archive,
        serde_json::to_vec(&doc_ed).unwrap().as_slice(),
        Some(trusted),
        true,
    )
    .expect_err("tampered Ed25519 must fail closed");
    assert_eq!(err_ed.code, prpl_diag::code::E033);

    let mut doc_pq = doc;
    doc_pq["pqc_signature"] = serde_json::Value::String(flip_first_hex_char(
        doc_pq["pqc_signature"].as_str().unwrap(),
    ));
    let err_pq = verify_release_signature(
        "cnsa-pkg",
        "1.0.0",
        archive,
        serde_json::to_vec(&doc_pq).unwrap().as_slice(),
        Some(trusted),
        true,
    )
    .expect_err("tampered ML-DSA-87 must fail closed");
    assert_eq!(err_pq.code, prpl_diag::code::E033);
}

fn build_v3_doc(
    alg: &str,
    archive_sha: &str,
    payload: &str,
    pub_hex: &str,
    sig_hex: &str,
) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "format_version": "prpl-release-v3",
        "name": "fw-pkg",
        "version": "2.0.0",
        "archive_sha256": archive_sha,
        "tree_sha256": sha256_hex(b"tree-v3"),
        "api_sha256": sha256_hex(b"api-v3"),
        "sbom_sha256": sha256_hex(b"sbom-v3"),
        "payload_sha256": sha256_hex(payload.as_bytes()),
        "algorithm": alg,
        "signature": sig_hex,
        "pqc_public_key": pub_hex,
        "pqc_signature": sig_hex,
    }))
    .unwrap()
}

#[test]
fn pure_mldsa87_and_lms_sha256_192_release_signatures() {
    let archive = b"cnsa2-firmware-bundle";
    let archive_sha = sha256_hex(archive);
    let payload = payload_v3(
        "fw-pkg",
        "2.0.0",
        &archive_sha,
        &sha256_hex(b"tree-v3"),
        &sha256_hex(b"api-v3"),
        &sha256_hex(b"sbom-v3"),
    );

    let (mldsa_pub, mldsa_sec) = mldsa87_keygen(&[0x55u8; 32]);
    let mldsa_pub_hex = to_hex(&mldsa_pub);
    let pq_sig = mldsa87_sign_ctx(&mldsa_sec, payload.as_bytes(), RELEASE_V3_CTX).unwrap();
    let doc_mldsa = build_v3_doc(
        "mldsa87",
        &archive_sha,
        &payload,
        &mldsa_pub_hex,
        &to_hex(&pq_sig),
    );
    let v = verify_release_signature(
        "fw-pkg",
        "2.0.0",
        archive,
        &doc_mldsa,
        Some(std::slice::from_ref(&mldsa_pub_hex)),
        true,
    )
    .expect("pure ML-DSA-87 passes with pinned trust-root key");
    assert!(v.provenance.starts_with("prpl-release-v3:mldsa87:"));

    let (lms_pk, lms_tree) = lms_sha256_192_keygen(&[0x77u8; 32], &[0x88u8; 16]);
    let lms_pk_hex = to_hex(&lms_pk);
    let lms_sig = lms_sha256_192_sign(
        &[0x77u8; 32],
        &[0x88u8; 16],
        &lms_tree,
        0,
        &[0x99u8; 24],
        payload.as_bytes(),
    );
    let doc_lms = build_v3_doc(
        "lms-sha256-192",
        &archive_sha,
        &payload,
        &lms_pk_hex,
        &to_hex(&lms_sig),
    );
    let vl = verify_release_signature(
        "fw-pkg",
        "2.0.0",
        archive,
        &doc_lms,
        Some(std::slice::from_ref(&lms_pk_hex)),
        true,
    )
    .expect("LMS-SHA256/192 passes with pinned trust-root key");
    assert!(vl.provenance.starts_with("prpl-release-v3:lms-sha256-192:"));

    let bad = verify_release_signature(
        "fw-pkg",
        "2.0.0",
        b"tampered-bytes",
        &doc_lms,
        Some(std::slice::from_ref(&lms_pk_hex)),
        true,
    )
    .expect_err("tampered archive fails closed");
    assert_eq!(bad.code, prpl_diag::code::E033);
}

#[test]
fn adversarial_algorithm_switch_cannot_bypass_trust_root_or_require_ed25519() {
    let archive = b"attacker-substituted-package";
    let archive_sha = sha256_hex(archive);
    let payload = payload_v3(
        "fw-pkg",
        "2.0.0",
        &archive_sha,
        &sha256_hex(b"tree-v3"),
        &sha256_hex(b"api-v3"),
        &sha256_hex(b"sbom-v3"),
    );
    let victim_ed_pk = to_hex(&ed25519_public_from_seed(&[0x11u8; 32]));
    let pinned = std::slice::from_ref(&victim_ed_pk);

    let (atk_mldsa_pub, atk_mldsa_sec) = mldsa87_keygen(&[0xAAu8; 32]);
    let atk_mldsa_sig =
        mldsa87_sign_ctx(&atk_mldsa_sec, payload.as_bytes(), RELEASE_V3_CTX).unwrap();
    let doc_mldsa = build_v3_doc(
        "mldsa87",
        &archive_sha,
        &payload,
        &to_hex(&atk_mldsa_pub),
        &to_hex(&atk_mldsa_sig),
    );
    let err_pin = verify_release_signature(
        "fw-pkg",
        "2.0.0",
        archive,
        &doc_mldsa,
        Some(pinned),
        false,
    )
    .expect_err(
        "mldsa87 with untrusted self-supplied key must be rejected when trusted_pubkeys is set",
    );
    assert_eq!(err_pin.code, prpl_diag::code::E033);
    let err_req = verify_release_signature("fw-pkg", "2.0.0", archive, &doc_mldsa, None, true)
        .expect_err(
            "mldsa87 with unpinned self-supplied key must be rejected when require_ed25519 is set",
        );
    assert_eq!(err_req.code, prpl_diag::code::E033);

    let (atk_lms_pk, atk_lms_tree) = lms_sha256_192_keygen(&[0xBBu8; 32], &[0xCCu8; 16]);
    let atk_lms_sig = lms_sha256_192_sign(
        &[0xBBu8; 32],
        &[0xCCu8; 16],
        &atk_lms_tree,
        0,
        &[0xDDu8; 24],
        payload.as_bytes(),
    );
    let doc_lms = build_v3_doc(
        "lms-sha256-192",
        &archive_sha,
        &payload,
        &to_hex(&atk_lms_pk),
        &to_hex(&atk_lms_sig),
    );
    let err_lms_pin =
        verify_release_signature("fw-pkg", "2.0.0", archive, &doc_lms, Some(pinned), false)
            .expect_err(
                "lms-sha256-192 with untrusted key must be rejected when trusted_pubkeys is set",
            );
    assert_eq!(err_lms_pin.code, prpl_diag::code::E033);
    let err_lms_req = verify_release_signature("fw-pkg", "2.0.0", archive, &doc_lms, None, true)
        .expect_err(
            "lms-sha256-192 with unpinned key must be rejected when require_ed25519 is set",
        );
    assert_eq!(err_lms_req.code, prpl_diag::code::E033);
}

fn build_hmac_doc(archive_sha: &str, payload: &str, sig_hex: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "name": "hmac-pkg",
        "version": "1.0.0",
        "archive_sha256": archive_sha,
        "tree_sha256": sha256_hex(b"tree"),
        "api_sha256": sha256_hex(b"api"),
        "sbom_sha256": sha256_hex(b"sbom"),
        "payload_sha256": sha256_hex(payload.as_bytes()),
        "algorithm": "hmac-sha256",
        "signature": sig_hex,
    }))
    .unwrap()
}

#[test]
fn adversarial_forged_hmac_sha256_rejected_and_real_hmac_verified() {
    let archive = b"hmac-release-archive";
    let archive_sha = sha256_hex(archive);
    let payload = prpl_pkg::canonical_release_payload(
        "hmac-pkg",
        "1.0.0",
        &archive_sha,
        &sha256_hex(b"tree"),
        &sha256_hex(b"api"),
        &sha256_hex(b"sbom"),
    );
    let forged_doc = build_hmac_doc(&archive_sha, &payload, &"00".repeat(32));

    // 1. Without a configured HMAC key, hmac-sha256 fails closed.
    let err_no_key = verify_release_signature_with_hmac_key(
        "hmac-pkg",
        "1.0.0",
        archive,
        &forged_doc,
        None,
        false,
        None,
    )
    .expect_err("forged hmac-sha256 without key must fail closed");
    assert_eq!(err_no_key.code, prpl_diag::code::E033);

    // 2. With a configured HMAC key, forged all-zeros MAC fails closed.
    let secret = b"test-release-hmac-secret";
    let err_forged = verify_release_signature_with_hmac_key(
        "hmac-pkg",
        "1.0.0",
        archive,
        &forged_doc,
        None,
        false,
        Some(secret),
    )
    .expect_err("forged all-zero hmac-sha256 must fail closed");
    assert_eq!(err_forged.code, prpl_diag::code::E033);

    // 3. Real HMAC-SHA256 verifies with the matching key, and fails with a wrong key.
    let valid_doc = build_hmac_doc(
        &archive_sha,
        &payload,
        &hmac_sha256_hex(secret, payload.as_bytes()),
    );
    let ok = verify_release_signature_with_hmac_key(
        "hmac-pkg",
        "1.0.0",
        archive,
        &valid_doc,
        None,
        false,
        Some(secret),
    )
    .expect("valid hmac-sha256 with matching key must pass");
    assert_eq!(ok.archive_sha256, archive_sha);

    let err_wrong_key = verify_release_signature_with_hmac_key(
        "hmac-pkg",
        "1.0.0",
        archive,
        &valid_doc,
        None,
        false,
        Some(b"wrong-secret"),
    )
    .expect_err("hmac-sha256 with wrong key must fail closed");
    assert_eq!(err_wrong_key.code, prpl_diag::code::E033);
}

#[test]
fn dual_ed25519_mldsa87_enforces_pqc_trust_root_pinning_when_pqc_keys_pinned() {
    let archive = b"prpl-release-v3-pinned-dual-payload";
    let archive_sha = sha256_hex(archive);
    let ed_seed = [0x42u8; 32];
    let ed_pk_hex = to_hex(&ed25519_public_from_seed(&ed_seed));
    let (pinned_mldsa_pub, pinned_mldsa_sec) = mldsa87_keygen(&[0x43u8; 32]);
    let pinned_mldsa_hex = to_hex(&pinned_mldsa_pub);
    let (unpinned_mldsa_pub, unpinned_mldsa_sec) = mldsa87_keygen(&[0x44u8; 32]);
    let (tree_sha, api_sha, sbom_sha) =
        (sha256_hex(b"tree"), sha256_hex(b"api"), sha256_hex(b"sbom"));
    let payload = payload_v3(
        "cnsa-pinned",
        "1.0.0",
        &archive_sha,
        &tree_sha,
        &api_sha,
        &sbom_sha,
    );
    let ed_sig = ed25519_sign(&ed_seed, payload.as_bytes());
    let pinned_pq_sig =
        mldsa87_sign_ctx(&pinned_mldsa_sec, payload.as_bytes(), RELEASE_V3_CTX).expect("mldsa87");
    let unpinned_pq_sig =
        mldsa87_sign_ctx(&unpinned_mldsa_sec, payload.as_bytes(), RELEASE_V3_CTX).expect("mldsa87");

    let trusted_dual = vec![ed_pk_hex.clone(), pinned_mldsa_hex.clone()];

    // 1. Both Ed25519 and ML-DSA-87 keys are in trusted_pubkeys -> passes.
    let valid_doc = serde_json::json!({
        "format_version": "prpl-release-v3",
        "name": "cnsa-pinned",
        "version": "1.0.0",
        "archive_sha256": archive_sha,
        "tree_sha256": tree_sha,
        "api_sha256": api_sha,
        "sbom_sha256": sbom_sha,
        "payload_sha256": sha256_hex(payload.as_bytes()),
        "algorithm": "ed25519+mldsa87",
        "public_key": ed_pk_hex,
        "signature": to_hex(&ed_sig),
        "pqc_algorithm": "ml-dsa-87",
        "pqc_public_key": pinned_mldsa_hex,
        "pqc_signature": to_hex(&pinned_pq_sig),
        "signed_by": "release-bot@prpl",
    });
    verify_release_signature(
        "cnsa-pinned",
        "1.0.0",
        archive,
        serde_json::to_vec(&valid_doc).unwrap().as_slice(),
        Some(&trusted_dual),
        true,
    )
    .expect("dual signature with both Ed25519 and ML-DSA-87 pinned must pass");

    // 2. Valid pinned Ed25519 + valid signature from an UNPINNED ML-DSA-87 keypair -> rejected.
    let mut unpinned_doc = valid_doc;
    unpinned_doc["pqc_public_key"] = serde_json::Value::String(to_hex(&unpinned_mldsa_pub));
    unpinned_doc["pqc_signature"] = serde_json::Value::String(to_hex(&unpinned_pq_sig));
    let err = verify_release_signature(
        "cnsa-pinned",
        "1.0.0",
        archive,
        serde_json::to_vec(&unpinned_doc).unwrap().as_slice(),
        Some(&trusted_dual),
        true,
    )
    .expect_err(
        "hybrid ed25519+mldsa87 must reject unpinned ML-DSA-87 key when PQC keys are pinned",
    );
    assert_eq!(err.code, prpl_diag::code::E033);
}
