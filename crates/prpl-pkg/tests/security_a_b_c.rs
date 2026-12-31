#![forbid(unsafe_code)]
//! Integration tests for Packaging Security A (Ed25519 + `archive_sha256`),
//! Security B (`[[freeze]]` across registry + path deps in `bell` and `bell@2` forms),
//! and Security C (`taint = "off"` fail-closed manifest policy).

use prpl_pkg::{
    DetailedDep, ValidationContext, canonical_release_payload, check_package_graph,
    fetch_dependency, hash_tree_sha256, parse_manifest, validate_manifest,
    verify_release_signature,
};
use prpl_stdlib::pure_modules::crypto_ext::{ed25519_public_from_seed, ed25519_sign};
use prpl_test_support::{ManifestBuilder, TempWorkspace};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let mut out = String::with_capacity(64);
    for b in h.finalize() {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn pack_tar_gz(src_dir: &Path, archive_path: &Path) -> Vec<u8> {
    let status = Command::new("tar")
        .args([
            "-czf",
            archive_path.to_str().expect("utf8 archive path"),
            "-C",
            src_dir.to_str().expect("utf8 src path"),
            "pkg.toml",
            "lib.prpl",
        ])
        .status()
        .expect("run tar");
    assert!(status.success(), "tar -czf failed");
    fs::read(archive_path).expect("read archive")
}

fn make_signed_release(
    ws: &TempWorkspace,
    name: &str,
    ver: &str,
    seed: &[u8; 32],
) -> (Vec<u8>, Vec<u8>, String) {
    let src_rel = format!("src_{name}_{ver}");
    ws.write_file(
        &format!("{src_rel}/pkg.toml"),
        &ManifestBuilder::new(name, ver).build_toml(),
    );
    ws.write_prpl(&format!("{src_rel}/lib.prpl"), "export let value = 42\n");
    let src_dir = ws.path().join(&src_rel);
    let tree_sha = hash_tree_sha256(&src_dir).expect("tree hash");

    let rel_dir = ws.path().join("registry").join(name).join(ver);
    fs::create_dir_all(&rel_dir).expect("create release dir");
    let archive_bytes = pack_tar_gz(&src_dir, &rel_dir.join("artifact.tar.gz"));
    let archive_sha = sha256_hex(&archive_bytes);
    let api_sha = sha256_hex(b"{}");
    let sbom_sha = sha256_hex(b"{}");
    let payload =
        canonical_release_payload(name, ver, &archive_sha, &tree_sha, &api_sha, &sbom_sha);
    let payload_sha = sha256_hex(payload.as_bytes());
    let pk = ed25519_public_from_seed(seed);
    let sig = ed25519_sign(seed, payload.as_bytes());
    let pk_hex = hex_bytes(&pk);
    let sig_doc = serde_json::json!({
        "name": name,
        "version": ver,
        "archive_sha256": archive_sha,
        "tree_sha256": tree_sha,
        "api_sha256": api_sha,
        "sbom_sha256": sbom_sha,
        "payload_sha256": payload_sha,
        "algorithm": "ed25519",
        "public_key": pk_hex,
        "signature": hex_bytes(&sig),
        "signed_by": "release-bot",
    });
    let sig_bytes = serde_json::to_vec_pretty(&sig_doc).expect("serialize signature.json");
    fs::write(rel_dir.join("signature.json"), &sig_bytes).expect("write signature.json");
    (archive_bytes, sig_bytes, pk_hex)
}

#[test]
fn signature_ed25519_verification_and_tamper_fail_closed_on_first_fetch() {
    let ws = TempWorkspace::new("sec_a_sig");
    let seed = [0x42u8; 32];
    let (archive, sig_bytes, pk_hex) = make_signed_release(&ws, "bell", "1.0.0", &seed);

    let verified = verify_release_signature(
        "bell",
        "1.0.0",
        &archive,
        &sig_bytes,
        Some(std::slice::from_ref(&pk_hex)),
        true,
    )
    .expect("valid Ed25519 signature must pass");
    assert_eq!(verified.archive_sha256, sha256_hex(&archive));

    // Tampered archive fails closed with E033.
    let mut bad_archive = archive.clone();
    bad_archive.push(0xFF);
    let err = verify_release_signature("bell", "1.0.0", &bad_archive, &sig_bytes, None, true)
        .expect_err("tampered archive must fail");
    assert_eq!(err.code, "E033");

    // Untrusted public key fails closed with E033.
    let other_pk = hex_bytes(&ed25519_public_from_seed(&[0x99u8; 32]));
    let err = verify_release_signature(
        "bell",
        "1.0.0",
        &archive,
        &sig_bytes,
        Some(&[other_pk]),
        true,
    )
    .expect_err("untrusted key must fail");
    assert_eq!(err.code, "E033");

    // Forged signature fails closed with E033.
    let mut forged_doc: serde_json::Value = serde_json::from_slice(&sig_bytes).unwrap();
    forged_doc["signature"] = serde_json::Value::String("00".repeat(64));
    let forged_bytes = serde_json::to_vec(&forged_doc).unwrap();
    let err = verify_release_signature("bell", "1.0.0", &archive, &forged_bytes, None, true)
        .expect_err("forged Ed25519 signature must fail");
    assert_eq!(err.code, "E033");

    // Unsigned sha256-digest rejected when require_ed25519 is true.
    let mut unsigned_doc: serde_json::Value = serde_json::from_slice(&sig_bytes).unwrap();
    unsigned_doc["algorithm"] = serde_json::Value::String("sha256-digest".to_owned());
    unsigned_doc["signature"] = unsigned_doc["payload_sha256"].clone();
    let unsigned_bytes = serde_json::to_vec(&unsigned_doc).unwrap();
    let err = verify_release_signature("bell", "1.0.0", &archive, &unsigned_bytes, None, true)
        .expect_err("unsigned artifact must fail when Ed25519 required");
    assert_eq!(err.code, "E033");

    // Local directory registry fetch extracts packed tarball and verifies signature.json on first lock.
    let mut regs = BTreeMap::new();
    regs.insert(
        "local".to_owned(),
        ws.path().join("registry").display().to_string(),
    );
    let cache = ws.path().join("cache");
    let spec = DetailedDep {
        version: Some("1.0.0".to_owned()),
        registry: Some("local".to_owned()),
        ..DetailedDep::default()
    };
    let fetched = fetch_dependency("bell", &spec, ws.path(), &regs, &cache)
        .expect("signed packed local registry fetch must succeed");
    assert!(fetched.root_dir.join("pkg.toml").is_file());
    assert!(fetched.root_dir.join("lib.prpl").is_file());

    // Tamper artifact.tar.gz in local registry -> first fetch fails closed with E033.
    let reg_archive = ws.path().join("registry/bell/1.0.0/artifact.tar.gz");
    fs::write(&reg_archive, b"tampered-bytes").expect("tamper archive");
    let tamper_err = fetch_dependency("bell", &spec, ws.path(), &regs, &cache)
        .expect_err("tampered local registry tarball must fail closed");
    assert_eq!(tamper_err.code, "E033");
}

#[test]
fn freeze_enforcement_blocks_path_and_registry_upgrades_for_bare_and_major_forms() {
    let ws = TempWorkspace::new("sec_b_freeze");
    ws.write_file(
        "bell/pkg.toml",
        &ManifestBuilder::new("bell", "2.1.0").build_toml(),
    );
    ws.write_prpl("bell/lib.prpl", "export let v = 21\n");
    ws.write_file(
        "registry/bell/2.1.0/pkg.toml",
        &ManifestBuilder::new("bell", "2.1.0").build_toml(),
    );
    ws.write_prpl("registry/bell/2.1.0/lib.prpl", "export let v = 21\n");
    ws.write_file(
        "registry/bell/2.0.0/pkg.toml",
        &ManifestBuilder::new("bell", "2.0.0").build_toml(),
    );
    ws.write_prpl("registry/bell/2.0.0/lib.prpl", "export let v = 20\n");

    let mut regs = BTreeMap::new();
    regs.insert(
        "local".to_owned(),
        ws.path().join("registry").display().to_string(),
    );
    let cache = ws.path().join("cache");

    for freeze_target in ["bell", "bell@2"] {
        let app_dir = ws
            .path()
            .join(format!("app_{}", freeze_target.replace('@', "_")));
        fs::create_dir_all(&app_dir).expect("mkdir app");
        let manifest_toml = ManifestBuilder::new("app", "1.0.0")
            .raw_section(&format!(
                "[dependencies]\nbell = {{ path = \"../bell\" }}\n\n[[freeze]]\npackage = \"{freeze_target}\"\nversion = \"2.0.0\"\nreason = \"Audited release only.\""
            ))
            .build_toml();
        fs::write(app_dir.join("pkg.toml"), &manifest_toml).expect("write app pkg.toml");
        let main_path = app_dir.join("main.prpl");
        fs::write(&main_path, "export fn main(): int { return 0 }\n").expect("write main.prpl");

        // 1. check_package_graph (used by prpl check & prpl sec) fails closed with E053 on path dep.
        let parsed = prpl_syntax::parse("export fn main(): int { return 0 }\n", "main.prpl");
        let diags = check_package_graph(&main_path, &parsed.program);
        assert!(
            diags.iter().any(|d| d.code == "E053"),
            "expected E053 for frozen path dep ({freeze_target}), got {diags:?}"
        );

        // 2. fetch_dependency (used by prpl lock) fails closed with E053 on path dep.
        let path_spec = DetailedDep {
            path: Some("../bell".to_owned()),
            ..DetailedDep::default()
        };
        let err = fetch_dependency("bell", &path_spec, &app_dir, &regs, &cache)
            .expect_err("fetch_dependency must reject upgraded frozen path dep");
        assert_eq!(err.code, "E053");

        // 3. fetch_dependency fails closed with E053 on upgraded registry dep (2.1.0 vs frozen 2.0.0).
        let reg_upgrade = DetailedDep {
            version: Some("2.1.0".to_owned()),
            registry: Some("local".to_owned()),
            ..DetailedDep::default()
        };
        let err = fetch_dependency("bell", &reg_upgrade, &app_dir, &regs, &cache)
            .expect_err("fetch_dependency must reject upgraded frozen registry dep");
        assert_eq!(err.code, "E053");

        // 4. Negative control: exact pinned registry version 2.0.0 succeeds.
        let reg_pinned = DetailedDep {
            version: Some("2.0.0".to_owned()),
            registry: Some("local".to_owned()),
            ..DetailedDep::default()
        };
        fetch_dependency("bell", &reg_pinned, &app_dir, &regs, &cache)
            .expect("exact pinned frozen version must succeed");
    }
}

#[test]
fn taint_policy_rejects_off_in_manifest_and_workspace_checks() {
    for level in [1u8, 2, 3] {
        let toml_off = ManifestBuilder::new("app", "1.0.0")
            .level(level)
            .raw_section("[compliance]\ntaint = \"off\"")
            .build_toml();
        let schema_err = prpl_pkg::manifest::parse_runtime_settings(&toml_off, "pkg.toml")
            .expect_err("taint = off must be rejected in schema validation");
        assert_eq!(schema_err.code, "E050");

        let manifest = parse_manifest(&toml_off, "pkg.toml").expect("parse manifest");
        let diags = validate_manifest(&manifest, "pkg.toml", &ValidationContext::default());
        assert!(
            diags.iter().any(|d| d.code == "E050"),
            "validate_manifest must reject taint = off at level {level}: {diags:?}"
        );
    }

    let ws_off = format!(
        "{}\nmembers = [\"a\"]\n\n[workspace.compliance]\ntaint = \"off\"\n",
        "[workspace]"
    );
    let ws_err = prpl_pkg::manifest::parse_runtime_settings(&ws_off, "pkg.toml")
        .expect_err("workspace.compliance.taint = off must fail closed");
    assert_eq!(ws_err.code, "E050");

    // Negative controls: warn and error are accepted.
    for valid_mode in ["warn", "error"] {
        let ok_toml = ManifestBuilder::new("app", "1.0.0")
            .level(2)
            .raw_section(&format!("[compliance]\ntaint = \"{valid_mode}\""))
            .build_toml();
        prpl_pkg::manifest::parse_runtime_settings(&ok_toml, "pkg.toml")
            .expect("valid taint mode must pass");
        let manifest = parse_manifest(&ok_toml, "pkg.toml").expect("parse valid manifest");
        let diags = validate_manifest(&manifest, "pkg.toml", &ValidationContext::default());
        assert!(
            diags.is_empty(),
            "unexpected diags for taint = {valid_mode}: {diags:?}"
        );
    }
}
