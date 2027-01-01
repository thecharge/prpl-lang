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
fn probe_host_state_collects_real_os_inventory_and_fails_closed() {
    let probed = probe_host_state();
    assert_eq!(probed.os, std::env::consts::OS);
    assert_eq!(probed.arch, std::env::consts::ARCH);
    assert_eq!(probed.source, "host_probe");
    assert!(
        !probed.binary_path.is_empty(),
        "real binary_path must be probed from current_exe"
    );
    assert!(probed.cpu_count >= 1, "real cpu_count must be >= 1");
    #[cfg(target_os = "linux")]
    {
        assert!(
            probed.total_mem_kib.is_some_and(|kb| kb > 0),
            "Linux host probe must read /proc/meminfo MemTotal"
        );
        assert!(
            probed
                .kernel_release
                .as_deref()
                .is_some_and(|k| !k.is_empty()),
            "Linux host probe must read /proc/sys/kernel/osrelease"
        );
    }
    assert_eq!(probed.state.host_abi_version, HOST_OTA_ABI_VERSION);
    assert!(probed.state.granted_capabilities.is_empty());
    assert_eq!(probed.caps_source, "fail_closed_empty");
}

#[test]
fn probe_host_state_reads_real_slot_abi_caps_and_version_descriptors() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("prpl");
    std::fs::write(&exe, b"bin").unwrap();
    std::fs::write(dir.path().join("ota_slot"), "slot_b\n").unwrap();
    std::fs::write(dir.path().join("ota_abi_version"), "3\n").unwrap();
    std::fs::write(
        dir.path().join("ota_capabilities.json"),
        r#"["net.https", "fs.read"]"#,
    )
    .unwrap();
    std::fs::write(dir.path().join("VERSION"), "2.4.0\n").unwrap();

    let env = HostProbeEnv {
        exe_path: Some(exe),
        proc_meminfo: Some("MemTotal:       16384000 kB\n".to_owned()),
        kernel_release: Some("6.8.0-test".to_owned()),
        cpu_count: 8,
        system_etc_dir: dir.path().join("missing-etc"),
        ..HostProbeEnv::default()
    };
    let probed = probe_host_state_from(&env);
    assert_eq!(probed.state.active_slot, OtaSlot::SlotB);
    assert!(probed.slot_source.starts_with("file:"));
    assert_eq!(probed.state.host_abi_version, 3);
    assert!(probed.abi_source.starts_with("file:"));
    assert_eq!(probed.state.active_version, "2.4.0");
    assert_eq!(probed.total_mem_kib, Some(16_384_000));
    assert_eq!(probed.cpu_count, 8);
    assert!(probed.state.granted_capabilities.contains("net.https"));
    assert!(probed.state.granted_capabilities.contains("fs.read"));
    assert!(probed.caps_source.starts_with("file:"));
}

#[test]
fn probe_host_state_detects_slot_b_from_cmdline_or_exe_path() {
    let dir = tempfile::tempdir().unwrap();
    let cmdline_env = HostProbeEnv {
        proc_cmdline: Some("root=/dev/sda2 rauc.slot=B quiet".to_owned()),
        cpu_count: 4,
        system_etc_dir: dir.path().to_path_buf(),
        ..HostProbeEnv::default()
    };
    let from_cmd = probe_host_state_from(&cmdline_env);
    assert_eq!(from_cmd.state.active_slot, OtaSlot::SlotB);
    assert_eq!(from_cmd.slot_source, "proc_cmdline");

    let path_env = HostProbeEnv {
        exe_path: Some(PathBuf::from("/opt/prpl/slot-b/bin/prpl")),
        cpu_count: 4,
        system_etc_dir: dir.path().to_path_buf(),
        ..HostProbeEnv::default()
    };
    let from_path = probe_host_state_from(&path_env);
    assert_eq!(from_path.state.active_slot, OtaSlot::SlotB);
    assert_eq!(from_path.slot_source, "exe_path");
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

#[test]
fn update_probe_helpers_and_arg_parser_edges() {
    assert_eq!(
        probe_slot_from_exe_path(Path::new("/opt/slot_b/prpl")),
        Some(OtaSlot::SlotB)
    );
    assert_eq!(
        probe_slot_from_exe_path(Path::new("/opt/slot-b/prpl")),
        Some(OtaSlot::SlotB)
    );
    assert_eq!(
        probe_slot_from_exe_path(Path::new("/opt/slot_a/prpl")),
        Some(OtaSlot::SlotA)
    );
    assert_eq!(
        probe_slot_from_exe_path(Path::new("/opt/slot-a/prpl")),
        Some(OtaSlot::SlotA)
    );
    assert_eq!(probe_slot_from_exe_path(Path::new("/usr/bin/prpl")), None);

    assert_eq!(parse_positive_abi("0"), None);
    assert_eq!(parse_positive_abi("1"), Some(1));
    assert_eq!(parse_positive_abi("abc"), None);

    let dir = tempfile::tempdir().expect("tempdir");
    let env_with_overrides = HostProbeEnv {
        exe_path: Some(dir.path().join("prpl")),
        system_etc_dir: dir.path().join("etc"),
        slot_env: Some("b".into()),
        abi_env: Some("9".into()),
        caps_file_env: None,
        proc_cmdline: None,
        proc_meminfo: Some("MemTotal: 4096 kB\n".into()),
        kernel_release: None,
        cpu_count: 2,
    };
    assert_eq!(
        probe_active_slot(&env_with_overrides),
        (OtaSlot::SlotB, "env:PRPL_OTA_SLOT".to_owned())
    );
    assert_eq!(
        probe_host_abi(&env_with_overrides),
        (9, "env:PRPL_OTA_HOST_ABI".to_owned())
    );
    // Empty VERSION file falls back to CARGO_PKG_VERSION; non-empty VERSION is returned.
    std::fs::write(dir.path().join("VERSION"), "   \n").expect("write empty version");
    assert_eq!(
        probe_active_version(&env_with_overrides),
        env!("CARGO_PKG_VERSION")
    );
    std::fs::write(dir.path().join("VERSION"), "9.8.7\n").expect("write version");
    assert_eq!(probe_active_version(&env_with_overrides), "9.8.7");
}

#[test]
fn update_capabilities_meminfo_and_load_errors() {
    let dir = tempfile::tempdir().expect("tempdir");
    let caps_arr = parse_capabilities_json(r#"["", "net", "fs"]"#).expect("arr");
    assert_eq!(caps_arr.len(), 2);
    assert!(caps_arr.contains("net") && caps_arr.contains("fs"));
    let caps_obj = parse_capabilities_json(r#"{"granted_capabilities":["","io"]}"#).expect("obj");
    assert_eq!(caps_obj.len(), 1);
    assert!(caps_obj.contains("io"));

    assert_eq!(parse_mem_total_kib("MemTotal: 1234 kB\n"), Some(1234));
    assert_eq!(parse_mem_total_kib("MemTotal:\n"), None);
    assert!(load_bundle(&dir.path().join("missing.json")).is_err());
    assert!(load_host(&dir.path().join("missing.json")).is_err());
    assert!(load_trust_key(&dir.path().join("missing.key").display().to_string()).is_err());
    let bad_json = dir.path().join("bad.json");
    std::fs::write(&bad_json, "{not-json").expect("write bad json");
    assert!(load_bundle(&bad_json).is_err());
    assert!(load_host(&bad_json).is_err());
}

#[test]
fn update_parse_args_strategy_and_evaluate_passed_edges() {
    // Missing flag values, empty values, dash-prefixed values, trailing-dash valid values, extra pos.
    for flag in [
        "--verify",
        "--host",
        "--trust-key",
        "--payload",
        "--provenance",
        "--health-cmd",
    ] {
        assert_eq!(parse_update_args(&s(&[flag])).err(), Some(3));
        assert_eq!(parse_update_args(&s(&[flag, ""])).err(), Some(3));
        assert_eq!(parse_update_args(&s(&[flag, "-x"])).err(), Some(3));
        let argv = s(&[flag, "val-"]);
        let ok = parse_update_args(&argv).expect("trailing dash allowed");
        assert!(
            ok.manifest.is_some()
                || ok.host.is_some()
                || ok.trust_key.is_some()
                || ok.payload.is_some()
                || ok.provenance.is_some()
                || ok.health_cmd.is_some()
        );
    }
    assert_eq!(parse_update_args(&s(&["--unknown"])).err(), Some(3));
    assert_eq!(
        parse_update_args(&s(&["verify", "a.json", "extra"])).err(),
        Some(3)
    );

    // Strategy check returns > 0 findings on ABI/capability escalation bundle.
    let fx = create_signed_fixture([0x44u8; 32], &["admin"], 99);
    let bundle = load_bundle(Path::new(&fx.manifest_path)).expect("bundle");
    let host = OtaHostState {
        host_abi_version: 1,
        granted_capabilities: BTreeSet::new(),
        active_slot: OtaSlot::SlotA,
        active_version: "1.0.0".into(),
    };
    let findings = run_ota_strategy_check(&host, &bundle, None).expect("strategy check");
    assert!(
        findings > 0,
        "expected ota strategy findings, got {findings}"
    );

    let base_plan = OtaVerifiedSwapPlan {
        action: OtaSwapAction::CommitAtomicSwap,
        target_slot: OtaSlot::SlotB,
        rollback_slot: OtaSlot::SlotA,
        trust_key_supplied: true,
        signature_verified: true,
        payload_verified: true,
        provenance_verified: false,
        abi_compatible: true,
        capability_escalation: false,
        self_check_measured: true,
        self_check_passed: true,
        reason: String::new(),
    };
    assert!(evaluate_passed(UpdateMode::Inspect, &base_plan, true, 5));
    assert!(!evaluate_passed(UpdateMode::Verify, &base_plan, true, 0));
    assert!(evaluate_passed(UpdateMode::Verify, &base_plan, false, 0));
    assert!(!evaluate_passed(UpdateMode::Verify, &base_plan, false, 1));
    assert!(!evaluate_passed(UpdateMode::Install, &base_plan, false, 1));
    assert!(evaluate_passed(UpdateMode::Install, &base_plan, false, 0));
}
