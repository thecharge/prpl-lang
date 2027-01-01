use super::*;
use prpl_stdlib::pure_modules::jwt_paseto::ed25519_pubkey;
use prpl_test_support::TempWorkspace;

fn fixture_bundle(
    seed: &[u8; 32],
    payload_sha: &str,
    provenance_sha: &str,
) -> (OtaHostState, OtaBundleManifest) {
    let pubkey = ed25519_pubkey(seed);
    let host = OtaHostState {
        host_abi_version: 1,
        granted_capabilities: BTreeSet::from(["net.https".to_owned()]),
        active_slot: OtaSlot::SlotA,
        active_version: "1.0.0".to_owned(),
    };
    let mut bundle = OtaBundleManifest {
        bundle_id: "rel-r04-1.0.1".to_owned(),
        version: "1.0.1".to_owned(),
        target_abi_version: 1,
        required_capabilities: BTreeSet::from(["net.https".to_owned()]),
        payload_sha256: payload_sha.to_owned(),
        slsa_provenance_sha256: provenance_sha.to_owned(),
        ed25519_pubkey_hex: hex_encode(&pubkey),
        ed25519_sig_hex: String::new(),
    };
    bundle.ed25519_sig_hex = sign_ota_bundle_ed25519(seed, &bundle);
    (host, bundle)
}

#[test]
fn pinned_key_rejects_self_signed_attacker_bundle() {
    let attacker_seed = [0x11u8; 32];
    let publisher_seed = [0x22u8; 32];
    let publisher_pk = ed25519_pubkey(&publisher_seed);
    let (_host, attacker_bundle) = fixture_bundle(&attacker_seed, &"a".repeat(64), &"b".repeat(64));

    assert!(verify_ota_ed25519_bundle(&attacker_bundle));
    assert!(!verify_ota_ed25519_bundle_with_pinned_key(
        &attacker_bundle,
        &publisher_pk
    ));
}

#[test]
fn verified_plan_fails_closed_without_trust_key_or_self_check() {
    let dir = TempWorkspace::new("ota_r04_plan");
    let payload_path = dir.path().join("payload.bin");
    let prov_path = dir.path().join("provenance.json");
    std::fs::write(&payload_path, b"prpl-ota-payload-bytes").unwrap();
    std::fs::write(&prov_path, b"{\"predicateType\":\"slsa\"}").unwrap();
    let payload_sha = sha256_file_hex(&payload_path).unwrap();
    let prov_sha = sha256_file_hex(&prov_path).unwrap();

    let seed = [0x33u8; 32];
    let pubkey = ed25519_pubkey(&seed);
    let (host, bundle) = fixture_bundle(&seed, &payload_sha, &prov_sha);

    let no_key = plan_verified_atomic_ab_update(
        &host,
        &bundle,
        &OtaVerificationOptions {
            trusted_pubkey: None,
            payload_path: Some(&payload_path),
            provenance_path: Some(&prov_path),
            require_payload: true,
            require_provenance: true,
            self_check_passed: Some(true),
        },
    );
    assert!(!no_key.trust_key_supplied);
    assert!(!no_key.signature_verified);
    assert_eq!(no_key.action, OtaSwapAction::RollbackFailClosed);

    let unmeasured = plan_verified_atomic_ab_update(
        &host,
        &bundle,
        &OtaVerificationOptions {
            trusted_pubkey: Some(&pubkey),
            payload_path: Some(&payload_path),
            provenance_path: Some(&prov_path),
            require_payload: true,
            require_provenance: true,
            self_check_passed: None,
        },
    );
    assert!(unmeasured.signature_verified);
    assert!(unmeasured.payload_verified);
    assert!(unmeasured.provenance_verified);
    assert!(!unmeasured.self_check_measured);
    assert!(!unmeasured.self_check_passed);
    assert_eq!(unmeasured.action, OtaSwapAction::RollbackFailClosed);

    let ok = plan_verified_atomic_ab_update(
        &host,
        &bundle,
        &OtaVerificationOptions {
            trusted_pubkey: Some(&pubkey),
            payload_path: Some(&payload_path),
            provenance_path: Some(&prov_path),
            require_payload: true,
            require_provenance: true,
            self_check_passed: Some(true),
        },
    );
    assert!(ok.self_check_measured);
    assert!(ok.self_check_passed);
    assert_eq!(ok.action, OtaSwapAction::CommitAtomicSwap);
}

#[test]
fn verified_plan_rejects_tampered_or_missing_payload_and_provenance() {
    let dir = TempWorkspace::new("ota_r04_artifacts");
    let payload_path = dir.path().join("payload.bin");
    let prov_path = dir.path().join("provenance.json");
    std::fs::write(&payload_path, b"good-payload").unwrap();
    std::fs::write(&prov_path, b"good-provenance").unwrap();
    let payload_sha = sha256_file_hex(&payload_path).unwrap();
    let prov_sha = sha256_file_hex(&prov_path).unwrap();

    let seed = [0x44u8; 32];
    let pubkey = ed25519_pubkey(&seed);
    let (host, bundle) = fixture_bundle(&seed, &payload_sha, &prov_sha);

    std::fs::write(&payload_path, b"tampered-payload").unwrap();
    let bad_payload = plan_verified_atomic_ab_update(
        &host,
        &bundle,
        &OtaVerificationOptions {
            trusted_pubkey: Some(&pubkey),
            payload_path: Some(&payload_path),
            provenance_path: Some(&prov_path),
            require_payload: true,
            require_provenance: false,
            self_check_passed: Some(true),
        },
    );
    assert!(!bad_payload.payload_verified);
    assert_eq!(bad_payload.action, OtaSwapAction::RollbackFailClosed);

    std::fs::write(&payload_path, b"good-payload").unwrap();
    std::fs::write(&prov_path, b"tampered-provenance").unwrap();
    let bad_prov = plan_verified_atomic_ab_update(
        &host,
        &bundle,
        &OtaVerificationOptions {
            trusted_pubkey: Some(&pubkey),
            payload_path: Some(&payload_path),
            provenance_path: Some(&prov_path),
            require_payload: true,
            require_provenance: false,
            self_check_passed: Some(true),
        },
    );
    assert!(bad_prov.payload_verified);
    assert!(!bad_prov.provenance_verified);
    assert_eq!(bad_prov.action, OtaSwapAction::RollbackFailClosed);

    let missing_payload = plan_verified_atomic_ab_update(
        &host,
        &bundle,
        &OtaVerificationOptions {
            trusted_pubkey: Some(&pubkey),
            payload_path: None,
            provenance_path: None,
            require_payload: true,
            require_provenance: false,
            self_check_passed: Some(true),
        },
    );
    assert!(!missing_payload.payload_verified);
    assert_eq!(missing_payload.action, OtaSwapAction::RollbackFailClosed);
}

#[test]
fn record_edges_with_key_flags_unpinned_or_wrong_key() {
    let dir = TempWorkspace::new("ota_r04_edges");
    let store = SqliteHyperGraph::open(&dir.path().join("ota.sqlite")).unwrap();
    let attacker_seed = [0x55u8; 32];
    let trusted_pk = ed25519_pubkey(&[0x66u8; 32]);
    let (host, bundle) = fixture_bundle(&attacker_seed, &"c".repeat(64), &"d".repeat(64));

    record_ota_bundle_edges_with_key(&store, &host, &bundle, Some(&trusted_pk)).unwrap();
    let csr = PackedCsrGraph::from_sqlite(&store).unwrap();
    let findings = evaluate_ota_csr(&csr);
    assert!(findings.iter().any(|f| f.rule == "ota_signature_invalid"));
}

#[test]
fn manifest_deserializes_artifact_sha256_alias() {
    let raw = serde_json::json!({
        "bundle_id": "alias-1",
        "version": "1.0.0",
        "target_abi_version": 1,
        "required_capabilities": [],
        "artifact_sha256": "a".repeat(64),
        "slsa_provenance_sha256": "b".repeat(64),
        "ed25519_pubkey_hex": "0".repeat(64),
        "ed25519_sig_hex": "0".repeat(128)
    });
    let parsed: OtaBundleManifest = serde_json::from_value(raw).unwrap();
    assert_eq!(parsed.payload_sha256, "a".repeat(64));
}
