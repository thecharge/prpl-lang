use super::*;
use prpl_query::ota_safety::{sha256_file_hex, sign_ota_bundle_ed25519};
use prpl_stdlib::pure_modules::jwt_paseto::ed25519_pubkey;

fn hex_bytes(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|v| (*v).to_owned()).collect()
}

struct SignedFixture {
    _dir: tempfile::TempDir,
    manifest_path: String,
    host_path: String,
    payload_path: String,
    provenance_path: String,
    trust_key_path: String,
    trust_key_hex: String,
}

fn create_signed_fixture(seed: [u8; 32], caps: &[&str], abi: u32) -> SignedFixture {
    let dir = tempfile::tempdir().unwrap();
    let payload_file = dir.path().join("payload.bin");
    let prov_file = dir.path().join("provenance.json");
    std::fs::write(&payload_file, b"prpl-verified-payload").unwrap();
    std::fs::write(
        &prov_file,
        b"{\"_type\":\"https://in-toto.io/Statement/v1\"}",
    )
    .unwrap();
    let payload_sha = sha256_file_hex(&payload_file).unwrap();
    let prov_sha = sha256_file_hex(&prov_file).unwrap();

    let pk = ed25519_pubkey(&seed);
    let pk_hex = hex_bytes(&pk);
    let trust_key_file = dir.path().join("publisher.pub");
    std::fs::write(&trust_key_file, format!("{pk_hex}\n")).unwrap();

    let cap_set: BTreeSet<String> = caps.iter().map(|c| (*c).to_owned()).collect();
    let mut bundle = OtaBundleManifest {
        bundle_id: "ota-r04-test".to_owned(),
        version: "1.2.3".to_owned(),
        target_abi_version: abi,
        required_capabilities: cap_set.clone(),
        payload_sha256: payload_sha,
        slsa_provenance_sha256: prov_sha,
        ed25519_pubkey_hex: pk_hex.clone(),
        ed25519_sig_hex: String::new(),
    };
    bundle.ed25519_sig_hex = sign_ota_bundle_ed25519(&seed, &bundle);

    let host = OtaHostState {
        host_abi_version: abi,
        granted_capabilities: cap_set,
        active_slot: OtaSlot::SlotA,
        active_version: "1.2.2".to_owned(),
    };

    let manifest_file = dir.path().join("manifest.json");
    let host_file = dir.path().join("host.json");
    std::fs::write(
        &manifest_file,
        serde_json::to_string_pretty(&bundle).unwrap(),
    )
    .unwrap();
    std::fs::write(&host_file, serde_json::to_string_pretty(&host).unwrap()).unwrap();

    SignedFixture {
        _dir: dir,
        manifest_path: manifest_file.to_string_lossy().into_owned(),
        host_path: host_file.to_string_lossy().into_owned(),
        payload_path: payload_file.to_string_lossy().into_owned(),
        provenance_path: prov_file.to_string_lossy().into_owned(),
        trust_key_path: trust_key_file.to_string_lossy().into_owned(),
        trust_key_hex: pk_hex,
    }
}

#[test]
fn probe_host_state_does_not_mirror_untrusted_capabilities() {
    let probed = probe_host_state();
    assert_eq!(probed.os, std::env::consts::OS);
    assert_eq!(probed.arch, std::env::consts::ARCH);
    assert_eq!(probed.source, "host_probe");
    assert_eq!(probed.state.host_abi_version, HOST_OTA_ABI_VERSION);
    assert!(probed.state.granted_capabilities.is_empty());
}

#[test]
fn verify_fails_closed_without_trust_key_or_payload_or_on_wrong_key() {
    let fx = create_signed_fixture([0x11u8; 32], &["net.https"], 1);
    let wrong_pk_hex = hex_bytes(&ed25519_pubkey(&[0x99u8; 32]));

    // Missing --trust-key
    assert_eq!(
        cmd_update(&s(&[
            "verify",
            &fx.manifest_path,
            "--host",
            &fx.host_path,
            "--payload",
            &fx.payload_path,
            "--json"
        ])),
        1
    );

    // Mismatched --trust-key
    assert_eq!(
        cmd_update(&s(&[
            "verify",
            &fx.manifest_path,
            "--host",
            &fx.host_path,
            "--trust-key",
            &wrong_pk_hex,
            "--payload",
            &fx.payload_path,
            "--json"
        ])),
        1
    );

    // Missing --payload
    assert_eq!(
        cmd_update(&s(&[
            "verify",
            &fx.manifest_path,
            "--host",
            &fx.host_path,
            "--trust-key",
            &fx.trust_key_hex,
            "--json"
        ])),
        1
    );
}

#[test]
fn verify_rejects_ungranted_caps_under_probed_host_and_tampered_files() {
    let fx = create_signed_fixture([0x22u8; 32], &["os.exec"], 1);

    // Without --host, probed host grants zero capabilities -> os.exec must be rejected!
    assert_eq!(
        cmd_update(&s(&[
            "verify",
            &fx.manifest_path,
            "--trust-key",
            &fx.trust_key_path,
            "--payload",
            &fx.payload_path,
            "--json"
        ])),
        1
    );

    // With matching --host, verify succeeds.
    assert_eq!(
        cmd_update(&s(&[
            "verify",
            &fx.manifest_path,
            "--host",
            &fx.host_path,
            "--trust-key",
            &fx.trust_key_path,
            "--payload",
            &fx.payload_path,
            "--provenance",
            &fx.provenance_path,
            "--json"
        ])),
        0
    );

    // Tampered payload file must fail closed.
    std::fs::write(&fx.payload_path, b"corrupted-payload").unwrap();
    assert_eq!(
        cmd_update(&s(&[
            "verify",
            &fx.manifest_path,
            "--host",
            &fx.host_path,
            "--trust-key",
            &fx.trust_key_path,
            "--payload",
            &fx.payload_path,
            "--json"
        ])),
        1
    );
}

#[test]
fn install_requires_measured_passing_health_cmd_and_inspect_is_read_only() {
    let fx = create_signed_fixture([0x33u8; 32], &[], 1);

    // inspect succeeds read-only without trust-key or payload.
    assert_eq!(cmd_update(&s(&["inspect", &fx.manifest_path, "--json"])), 0);

    // install without --health-cmd defaults self_check_passed to false -> fail closed!
    assert_eq!(
        cmd_update(&s(&[
            "install",
            &fx.manifest_path,
            "--trust-key",
            &fx.trust_key_hex,
            "--payload",
            &fx.payload_path,
            "--json"
        ])),
        1
    );

    // install with failing --health-cmd -> fail closed!
    assert_eq!(
        cmd_update(&s(&[
            "install",
            &fx.manifest_path,
            "--trust-key",
            &fx.trust_key_hex,
            "--payload",
            &fx.payload_path,
            "--health-cmd",
            "false",
            "--json"
        ])),
        1
    );

    // install with passing --health-cmd -> succeeds!
    assert_eq!(
        cmd_update(&s(&[
            "install",
            &fx.manifest_path,
            "--trust-key",
            &fx.trust_key_hex,
            "--payload",
            &fx.payload_path,
            "--health-cmd",
            "true",
            "--json"
        ])),
        0
    );
}
