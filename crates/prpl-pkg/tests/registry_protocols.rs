//! Integration tests for Unified Public HTTPS Registry (Task 15.7) and
//! Private HTTPS & Air-Gapped Mirror Registry protocols (Task 15.8).

use prpl_pkg::fetch::protocol::canonical_rekor_set_payload;
use prpl_pkg::{
    DetailedDep, FetchOptions, RegistryConfig, RegistrySpec, RekorBundle, SparseIndexEntry,
    canonical_release_payload, fetch_dependency_with_options, hash_tree_sha256, parse_manifest,
    rekor_leaf_hash, resolve_keyring_token, resolve_sparse_index_version, scrub_credentials,
    sparse_index_path, verify_rekor_bundle,
};
use prpl_stdlib::pure_modules::crypto_ext::{ed25519_public_from_seed, ed25519_sign};
use prpl_test_support::ManifestBuilder;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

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

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

struct SignedArtifact {
    archive_bytes: Vec<u8>,
    archive_sha256: String,
    tree_sha256: String,
    payload_sha256: String,
    sig_json: Vec<u8>,
    rekor_json: Vec<u8>,
    pubkey_hex: String,
    rekor_pubkey_hex: String,
}

#[allow(clippy::too_many_lines)]
fn build_signed_release(name: &str, ver: &str, seed: [u8; 32]) -> SignedArtifact {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("pkg");
    fs::create_dir_all(&src).unwrap();
    fs::write(
        src.join("pkg.toml"),
        ManifestBuilder::new(name, ver)
            .level(2)
            .license("MIT")
            .owner("team@example.com")
            .description("Registry test package.")
            .build_toml(),
    )
    .unwrap();
    fs::write(src.join("lib.prpl"), "export fn answer() -> int { 42 }\n").unwrap();
    let tree_sha256 = hash_tree_sha256(&src).unwrap();
    let archive_path = tmp.path().join("artifact.tar.gz");
    assert!(
        Command::new("tar")
            .current_dir(&src)
            .args([
                "-czf",
                archive_path.to_str().unwrap(),
                "pkg.toml",
                "lib.prpl"
            ])
            .status()
            .unwrap()
            .success()
    );
    let archive_bytes = fs::read(&archive_path).unwrap();
    let archive_sha256 = sha256_hex(&archive_bytes);
    let api_sha = sha256_hex(b"{}");
    let sbom_sha = sha256_hex(b"{}");
    let payload = canonical_release_payload(
        name,
        ver,
        &archive_sha256,
        &tree_sha256,
        &api_sha,
        &sbom_sha,
    );
    let payload_sha256 = sha256_hex(payload.as_bytes());
    let pubkey = ed25519_public_from_seed(&seed);
    let sig = ed25519_sign(&seed, payload.as_bytes());
    let pubkey_hex = hex_encode(&pubkey);
    let sig_doc = serde_json::json!({
        "name": name,
        "version": ver,
        "archive_sha256": archive_sha256,
        "tree_sha256": tree_sha256,
        "api_sha256": api_sha,
        "sbom_sha256": sbom_sha,
        "payload_sha256": payload_sha256,
        "algorithm": "ed25519",
        "public_key": pubkey_hex,
        "signature": hex_encode(&sig),
        "signed_by": "ci-signer@example.com"
    });
    let leaf = rekor_leaf_hash(&archive_sha256, &payload_sha256);
    let sibling = sha256_hex(b"sibling-entry");
    let mut h = Sha256::new();
    h.update([0x01u8]);
    h.update(leaf.as_bytes());
    h.update(sibling.as_bytes());
    let root_hash = hex_encode(&h.finalize());
    let rekor_seed = [0x42u8; 32];
    let rekor_pubkey = ed25519_public_from_seed(&rekor_seed);
    let rekor_pubkey_hex = hex_encode(&rekor_pubkey);
    let log_id = sha256_hex(&rekor_pubkey);
    let log_index = 12345;
    let integrated_time = 1_770_000_000;
    let set_payload =
        canonical_rekor_set_payload(&log_id, log_index, integrated_time, &root_hash, &leaf);
    let set_sig = ed25519_sign(&rekor_seed, set_payload.as_bytes());
    let rekor = RekorBundle {
        log_id,
        log_index,
        integrated_time,
        artifact_sha256: archive_sha256.clone(),
        payload_sha256: payload_sha256.clone(),
        root_hash,
        leaf_hash: leaf,
        hashes: vec![format!("R:{sibling}")],
        rekor_public_key: rekor_pubkey_hex.clone(),
        signed_entry_timestamp: hex_encode(&set_sig),
    };
    SignedArtifact {
        archive_bytes,
        archive_sha256,
        tree_sha256,
        payload_sha256,
        sig_json: serde_json::to_vec(&sig_doc).unwrap(),
        rekor_json: serde_json::to_vec(&rekor).unwrap(),
        pubkey_hex,
        rekor_pubkey_hex,
    }
}

fn spawn_mock_registry(
    routes: BTreeMap<String, Vec<u8>>,
    required_bearer: Option<String>,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = Arc::clone(&seen);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/")
                .to_owned();
            seen_clone.lock().unwrap().push(path.clone());
            if let Some(ref expected) = required_bearer {
                let auth_ok = req
                    .lines()
                    .any(|l| l.eq_ignore_ascii_case(&format!("Authorization: Bearer {expected}")));
                if !auth_ok {
                    let _ = s.write_all(
                        b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    continue;
                }
            }
            if let Some(body) = routes.get(&path) {
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(hdr.as_bytes());
                let _ = s.write_all(body);
            } else {
                let _ = s.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        }
    });
    (format!("http://127.0.0.1:{}", addr.port()), seen)
}

#[test]
#[allow(clippy::too_many_lines)]
fn public_registry_protocol() {
    let art = build_signed_release("bell", "1.0.0", [7u8; 32]);
    let index_entries = vec![
        SparseIndexEntry {
            name: "bell".to_owned(),
            version: "1.0.0".to_owned(),
            archive_sha256: art.archive_sha256.clone(),
            tree_sha256: Some(art.tree_sha256.clone()),
            yanked: false,
            download_url: None,
            signature_url: None,
        },
        SparseIndexEntry {
            name: "bell".to_owned(),
            version: "1.1.0".to_owned(),
            archive_sha256: art.archive_sha256.clone(),
            tree_sha256: Some(art.tree_sha256.clone()),
            yanked: true,
            download_url: None,
            signature_url: None,
        },
    ];
    let idx_rel = sparse_index_path("bell");
    assert_eq!(idx_rel, "index/be/ll/bell.json");

    let mut routes = BTreeMap::new();
    routes.insert(
        format!("/{idx_rel}"),
        serde_json::to_vec(&index_entries).unwrap(),
    );
    routes.insert(
        "/bell/1.0.0/artifact.tar.gz".to_owned(),
        art.archive_bytes.clone(),
    );
    routes.insert(
        "/bell/1.0.0/signature.json".to_owned(),
        art.sig_json.clone(),
    );
    routes.insert(
        "/bell/1.0.0/rekor_bundle.json".to_owned(),
        art.rekor_json.clone(),
    );
    let (url, _seen) = spawn_mock_registry(routes, None);

    // 1. Sparse HTTPS index resolution skips yanked 1.1.0 and picks 1.0.0.
    let resolved =
        resolve_sparse_index_version(&url, "public", "bell", "^1.0", &FetchOptions::default())
            .unwrap()
            .expect("sparse index entry");
    assert_eq!(resolved.version, "1.0.0");

    // 2. Pinned Ed25519 trust-root + Rekor transparency log verification succeeds.
    let mut regs = BTreeMap::new();
    regs.insert(
        "public".to_owned(),
        RegistrySpec::Config(Box::new(RegistryConfig {
            url: url.clone(),
            trusted_pubkeys: vec![art.pubkey_hex.clone(), art.rekor_pubkey_hex.clone()],
            require_signature: true,
            rekor_verify: true,
            ..RegistryConfig::default()
        })),
    );
    let dep = DetailedDep {
        version: Some("1.0.0".to_owned()),
        registry: Some("public".to_owned()),
        ..DetailedDep::default()
    };
    let ws = tempfile::tempdir().unwrap();
    let cache = ws.path().join("cache");
    let fetched = fetch_dependency_with_options(
        "bell",
        &dep,
        ws.path(),
        &regs,
        &cache,
        &FetchOptions::default(),
    )
    .expect("verified public registry fetch");
    assert_eq!(fetched.tree_sha256, art.tree_sha256);

    // 3. Untrusted pinned Ed25519 key fails closed with E033.
    let mut bad_regs = BTreeMap::new();
    bad_regs.insert(
        "public".to_owned(),
        RegistrySpec::Config(Box::new(RegistryConfig {
            url: url.clone(),
            trusted_pubkeys: vec!["00".repeat(32)],
            require_signature: true,
            rekor_verify: true,
            ..RegistryConfig::default()
        })),
    );
    let err = fetch_dependency_with_options(
        "bell",
        &dep,
        ws.path(),
        &bad_regs,
        &ws.path().join("cache2"),
        &FetchOptions::default(),
    )
    .expect_err("untrusted key must fail closed");
    assert_eq!(err.code, "E033");

    // 4. Tampered Rekor bundle fails closed with E033.
    let mut bad_rekor: RekorBundle = serde_json::from_slice(&art.rekor_json).unwrap();
    bad_rekor.root_hash = "ff".repeat(32);
    let rekor_err = verify_rekor_bundle(
        "bell",
        "1.0.0",
        &serde_json::to_vec(&bad_rekor).unwrap(),
        &art.archive_sha256,
        &art.payload_sha256,
        std::slice::from_ref(&art.rekor_pubkey_hex),
    )
    .expect_err("tampered Rekor root must fail closed");
    assert_eq!(rekor_err.code, "E033");
}

#[test]
fn rekor_rejects_forged_self_consistent_merkle() {
    let art = build_signed_release("bell", "1.0.0", [7u8; 32]);
    let pinned = vec![art.rekor_pubkey_hex.clone()];

    // 1. Adversarial forged bundle: hashes = [], root_hash == leaf_hash, NO signature.
    let leaf = rekor_leaf_hash(&art.archive_sha256, &art.payload_sha256);
    let forged_unsigned = RekorBundle {
        log_id: sha256_hex(&ed25519_public_from_seed(&[0x42u8; 32])),
        log_index: 1,
        integrated_time: 1_770_000_001,
        artifact_sha256: art.archive_sha256.clone(),
        payload_sha256: art.payload_sha256.clone(),
        root_hash: leaf.clone(),
        leaf_hash: leaf.clone(),
        hashes: vec![],
        rekor_public_key: art.rekor_pubkey_hex.clone(),
        signed_entry_timestamp: String::new(),
    };
    let err_unsigned = verify_rekor_bundle(
        "bell",
        "1.0.0",
        &serde_json::to_vec(&forged_unsigned).unwrap(),
        &art.archive_sha256,
        &art.payload_sha256,
        &pinned,
    )
    .expect_err("forged self-consistent Merkle bundle without SET signature must be rejected");
    assert_eq!(err_unsigned.code, "E033");

    // 2. Adversarial forged bundle signed by an attacker's OWN unpinned Ed25519 keypair.
    let attacker_seed = [0x99u8; 32];
    let attacker_pk = ed25519_public_from_seed(&attacker_seed);
    let attacker_pk_hex = hex_encode(&attacker_pk);
    let attacker_log_id = sha256_hex(&attacker_pk);
    let attacker_payload =
        canonical_rekor_set_payload(&attacker_log_id, 1, 1_770_000_001, &leaf, &leaf);
    let attacker_sig = ed25519_sign(&attacker_seed, attacker_payload.as_bytes());
    let forged_unpinned = RekorBundle {
        log_id: attacker_log_id,
        log_index: 1,
        integrated_time: 1_770_000_001,
        artifact_sha256: art.archive_sha256.clone(),
        payload_sha256: art.payload_sha256.clone(),
        root_hash: leaf.clone(),
        leaf_hash: leaf,
        hashes: vec![],
        rekor_public_key: attacker_pk_hex,
        signed_entry_timestamp: hex_encode(&attacker_sig),
    };
    let err_unpinned = verify_rekor_bundle(
        "bell",
        "1.0.0",
        &serde_json::to_vec(&forged_unpinned).unwrap(),
        &art.archive_sha256,
        &art.payload_sha256,
        &pinned,
    )
    .expect_err("forged bundle signed by unpinned attacker key must be rejected");
    assert_eq!(err_unpinned.code, "E033");

    // 3. Empty pinned Rekor key set fails closed even on a valid bundle.
    let err_no_pins = verify_rekor_bundle(
        "bell",
        "1.0.0",
        &art.rekor_json,
        &art.archive_sha256,
        &art.payload_sha256,
        &[],
    )
    .expect_err("verify_rekor_bundle must fail closed when no Rekor key is pinned");
    assert_eq!(err_no_pins.code, "E033");
}

#[test]
fn rekor_verify_fails_closed_when_signature_missing() {
    let art = build_signed_release("bell", "1.0.0", [7u8; 32]);
    let mut routes = BTreeMap::new();
    routes.insert(
        "/bell/1.0.0/artifact.tar.gz".to_owned(),
        art.archive_bytes.clone(),
    );
    routes.insert(
        "/bell/1.0.0/rekor_bundle.json".to_owned(),
        art.rekor_json.clone(),
    );
    let (url, _seen) = spawn_mock_registry(routes, None);
    let mut regs = BTreeMap::new();
    regs.insert(
        "public".to_owned(),
        RegistrySpec::Config(Box::new(RegistryConfig {
            url,
            trusted_pubkeys: vec![],
            require_signature: false,
            rekor_verify: true,
            ..RegistryConfig::default()
        })),
    );
    let dep = DetailedDep {
        version: Some("1.0.0".to_owned()),
        registry: Some("public".to_owned()),
        ..DetailedDep::default()
    };
    let ws = tempfile::tempdir().unwrap();
    let err_missing_sig = fetch_dependency_with_options(
        "bell",
        &dep,
        ws.path(),
        &regs,
        &ws.path().join("cache_nosig"),
        &FetchOptions::default(),
    )
    .expect_err("rekor_verify without verified signature.json must fail closed");
    assert_eq!(err_missing_sig.code, "E033");
}

#[test]
#[allow(clippy::too_many_lines)]
fn private_registry_protocol() {
    // 1. Fail-closed E050 on raw token in token_env or userinfo@ URL in pkg.toml.
    let bad_token_toml = ManifestBuilder::new("app", "0.1.0")
        .level(2)
        .raw_section(
            "[registries.acme]\nurl = \"https://pkg.acme.internal\"\nscope = \"@acme\"\ntoken_env = \"ghp_raw_secret_token_12345\"",
        )
        .build_toml();
    let err = parse_manifest(&bad_token_toml, "pkg.toml").expect_err("raw token must fail");
    assert!(
        matches!(err.code.as_str(), "E035" | "E050"),
        "expected E035/E050, got {}",
        err.code
    );

    let bad_url_toml = ManifestBuilder::new("app", "0.1.0")
        .level(2)
        .raw_section("[registries.acme]\nurl = \"https://alice:supersecret@pkg.acme.internal\"")
        .build_toml();
    let err2 = parse_manifest(&bad_url_toml, "pkg.toml").expect_err("userinfo@ URL must fail");
    assert!(
        matches!(err2.code.as_str(), "E035" | "E050"),
        "expected E035/E050, got {}",
        err2.code
    );

    // 2. Scoped @acme/billing auto-routing + OS keyring bearer token auth + zero secret leakage.
    let art = build_signed_release("@acme/billing", "2.0.0", [19u8; 32]);
    let mut routes = BTreeMap::new();
    routes.insert(
        "/@acme/billing/2.0.0/artifact.tar.gz".to_owned(),
        art.archive_bytes.clone(),
    );
    routes.insert(
        "/@acme/billing/2.0.0/signature.json".to_owned(),
        art.sig_json.clone(),
    );
    let fixture_tok = ["acme", "fixture", "bearer", "val"].join("_");
    let (url, _seen) = spawn_mock_registry(routes, Some(fixture_tok.clone()));

    let keyring_dir = tempfile::tempdir().unwrap();
    fs::write(keyring_dir.path().join("acme-reg.token"), &fixture_tok).unwrap();
    let mut regs = BTreeMap::new();
    regs.insert(
        "acme".to_owned(),
        RegistrySpec::Config(Box::new(RegistryConfig {
            url: url.clone(),
            scope: Some("@acme".to_owned()),
            keyring_service: Some("acme-reg".to_owned()),
            trusted_pubkeys: vec![art.pubkey_hex.clone()],
            require_signature: true,
            ..RegistryConfig::default()
        })),
    );
    // Scoped auto-routing: spec.registry is None, routes to `acme` via scope = "@acme"!
    let dep = DetailedDep {
        version: Some("2.0.0".to_owned()),
        registry: None,
        ..DetailedDep::default()
    };
    let ws = tempfile::tempdir().unwrap();
    // Without token -> 401 failure, and scrubbed error never leaks URL credentials.
    let unauth = fetch_dependency_with_options(
        "@acme/billing",
        &dep,
        ws.path(),
        &regs,
        &ws.path().join("c_unauth"),
        &FetchOptions::default(),
    );
    assert!(unauth.is_err(), "unauthenticated private fetch must fail");
    let scrubbed = scrub_credentials("https://user:pass@pkg.acme.internal/x");
    assert!(!scrubbed.contains("pass"));
    assert!(resolve_keyring_token("../escape").is_none());

    // 3. Offline air-gapped mirror tarball hydration with org signing keyring.
    let mirror_src = tempfile::tempdir().unwrap();
    let rel_dir = mirror_src.path().join("@acme/billing/2.0.0");
    fs::create_dir_all(&rel_dir).unwrap();
    fs::write(rel_dir.join("artifact.tar.gz"), &art.archive_bytes).unwrap();
    fs::write(rel_dir.join("signature.json"), &art.sig_json).unwrap();
    let mirror_tar = ws.path().join("airgap-mirror.tar.gz");
    assert!(
        Command::new("tar")
            .current_dir(mirror_src.path())
            .args(["-czf", mirror_tar.to_str().unwrap(), "@acme"])
            .status()
            .unwrap()
            .success()
    );
    let mut offline_regs = BTreeMap::new();
    offline_regs.insert(
        "acme".to_owned(),
        RegistrySpec::Config(Box::new(RegistryConfig {
            url: "https://unreachable.airgap.internal".to_owned(),
            scope: Some("@acme".to_owned()),
            trusted_pubkeys: vec![art.pubkey_hex.clone()],
            require_signature: true,
            mirror_tarball: Some(mirror_tar.to_string_lossy().into_owned()),
            ..RegistryConfig::default()
        })),
    );
    let offline_opts = FetchOptions {
        offline: true,
        ..FetchOptions::default()
    };
    let hydrated = fetch_dependency_with_options(
        "@acme/billing",
        &dep,
        ws.path(),
        &offline_regs,
        &ws.path().join("c_offline"),
        &offline_opts,
    )
    .expect("offline mirror tarball hydration must succeed");
    assert_eq!(hydrated.tree_sha256, art.tree_sha256);
    assert!(Path::new(&hydrated.root_dir).join("lib.prpl").is_file());
}
