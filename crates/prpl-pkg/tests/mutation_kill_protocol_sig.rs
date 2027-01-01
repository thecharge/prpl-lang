//! Targeted mutation-killing tests for `prpl-pkg::fetch::{protocol, signature}`.

use prpl_pkg::fetch::protocol::{
    canonical_rekor_set_payload, merge_registry_fetch_options, resolve_registry_for_dep,
};
use prpl_pkg::fetch::{
    FetchOptions, RekorBundle, SparseIndexEntry, canonical_release_payload,
    hydrate_from_mirror_tarball, parse_sparse_index, rekor_leaf_hash, resolve_keyring_token,
    select_sparse_entry, sparse_index_path, verify_rekor_bundle, verify_release_signature,
    verify_release_signature_with_hmac_key,
};
use prpl_pkg::manifest::{AuthEnvConfig, RegistryConfig, RegistrySpec};
use prpl_stdlib::crypto::to_hex;
use prpl_stdlib::pure_modules::crypto_ext::{ed25519_public_from_seed, ed25519_sign};
use prpl_stdlib::pure_modules::pqc_lattice::{
    lms_sha256_192_keygen, lms_sha256_192_sign, mldsa87_keygen, mldsa87_sign_ctx,
};
use prpl_test_support::TempWorkspace;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::process::Command;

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

fn make_rekor_bundle(seed: &[u8; 32], art: &str, pay: &str, side: &str, sib: &str) -> RekorBundle {
    let pk = ed25519_public_from_seed(seed);
    let pk_hex = to_hex(&pk);
    let log_id = sha256_hex(&pk);
    let leaf = rekor_leaf_hash(art, pay);
    let mut h = Sha256::new();
    h.update([0x01u8]);
    if side == "L" {
        h.update(sib.to_ascii_lowercase().as_bytes());
        h.update(leaf.as_bytes());
    } else {
        h.update(leaf.as_bytes());
        h.update(sib.to_ascii_lowercase().as_bytes());
    }
    let root_hash = to_hex(&h.finalize());
    let set_payload = canonical_rekor_set_payload(&log_id, 42, 1_700_000_000, &root_hash, &leaf);
    let sig = ed25519_sign(seed, set_payload.as_bytes());
    RekorBundle {
        log_id,
        log_index: 42,
        integrated_time: 1_700_000_000,
        artifact_sha256: art.to_owned(),
        payload_sha256: pay.to_owned(),
        root_hash,
        leaf_hash: leaf,
        hashes: vec![format!("{side}:{sib}")],
        rekor_public_key: format!("ED25519:{}", pk_hex.to_ascii_uppercase()),
        signed_entry_timestamp: to_hex(&sig),
    }
}

#[test]
fn protocol_sparse_index_and_select_edge_cases() {
    assert_eq!(sparse_index_path("@acme/widget"), "index/acme/widget.json");
    assert_eq!(sparse_index_path("a"), "index/1/a.json");
    assert_eq!(sparse_index_path("ab"), "index/2/ab.json");
    assert_eq!(sparse_index_path("abc"), "index/3/a/abc.json");
    assert_eq!(sparse_index_path("abcd"), "index/ab/cd/abcd.json");

    assert!(parse_sparse_index(&[0xFF, 0xFE]).is_err());
    assert!(parse_sparse_index(b"   \n\t ").expect("empty").is_empty());

    let single = json!({
        "name": "demo",
        "version": "1.0.0",
        "archive_sha256": "00"
    });
    let parsed_single =
        parse_sparse_index(serde_json::to_string(&single).unwrap().as_bytes()).expect("single");
    assert_eq!(parsed_single.len(), 1);
    assert_eq!(parsed_single[0].version, "1.0.0");

    let entries = vec![
        SparseIndexEntry {
            name: "demo".into(),
            version: "not-semver".into(),
            archive_sha256: "00".into(),
            tree_sha256: None,
            yanked: false,
            download_url: None,
            signature_url: None,
        },
        SparseIndexEntry {
            name: "demo".into(),
            version: "1.0.0".into(),
            archive_sha256: "11".into(),
            tree_sha256: None,
            yanked: false,
            download_url: None,
            signature_url: None,
        },
        SparseIndexEntry {
            name: "demo".into(),
            version: "1.2.0".into(),
            archive_sha256: "22".into(),
            tree_sha256: None,
            yanked: false,
            download_url: None,
            signature_url: None,
        },
    ];
    assert!(select_sparse_entry(&entries, "not a req!").is_none());
    let picked = select_sparse_entry(&entries, "^1.0").expect("picked");
    assert_eq!(picked.version, "1.2.0");
}

#[test]
fn protocol_rekor_hashes_and_valid_verification() {
    let art = sha256_hex(b"artifact-bytes");
    let pay = sha256_hex(b"payload-bytes");
    let leaf_lower = rekor_leaf_hash(&art, &pay);
    let leaf_upper = rekor_leaf_hash(&art.to_ascii_uppercase(), &pay.to_ascii_uppercase());
    assert_eq!(leaf_lower, leaf_upper);
    assert_eq!(leaf_lower.len(), 64);

    let mut manual = Sha256::new();
    manual.update([0x00u8]);
    manual.update(art.as_bytes());
    manual.update(b":");
    manual.update(pay.as_bytes());
    assert_eq!(leaf_lower, to_hex(&manual.finalize()));
    assert_ne!(leaf_lower, rekor_leaf_hash(&art, &sha256_hex(b"other")));

    let set_p = canonical_rekor_set_payload("AABB", 1, 2, "CCDD", "EEFF");
    assert_eq!(
        set_p,
        "prpl-rekor-set-v1\nlog_id=aabb\nlog_index=1\nintegrated_time=2\nroot_hash=ccdd\nleaf_hash=eeff\n"
    );

    let seed = [0x44u8; 32];
    let pk_hex = to_hex(&ed25519_public_from_seed(&seed));
    let sib = sha256_hex(b"sibling-node");

    // Verify L-side Merkle proof with uppercase ED25519: prefix and empty pin filtered out.
    let bundle_l = make_rekor_bundle(&seed, &art, &pay, "L", &sib);
    let pins = vec![String::new(), format!("ed25519:{pk_hex}")];
    let ok_l = verify_rekor_bundle(
        "demo",
        "1.0.0",
        &serde_json::to_vec(&bundle_l).unwrap(),
        &art,
        &pay,
        &pins,
    )
    .expect("valid L bundle");
    assert_eq!(ok_l.log_index, 42);

    // Verify R-side Merkle proof as well.
    let bundle_r = make_rekor_bundle(&seed, &art, &pay, "R", &sib);
    verify_rekor_bundle(
        "demo",
        "1.0.0",
        &serde_json::to_vec(&bundle_r).unwrap(),
        &art,
        &pay,
        &pins,
    )
    .expect("valid R bundle");
}

fn assert_rekor_err(bundle: &RekorBundle, art: &str, pay: &str, pins: &[String]) {
    let raw = serde_json::to_vec(bundle).unwrap();
    assert!(verify_rekor_bundle("p", "1.0.0", &raw, art, pay, pins).is_err());
}

#[test]
fn protocol_rekor_rejection_paths() {
    let art = sha256_hex(b"art");
    let pay = sha256_hex(b"pay");
    let seed = [0x55u8; 32];
    let pk_hex = to_hex(&ed25519_public_from_seed(&seed));
    let sib = sha256_hex(b"sib");
    let base = make_rekor_bundle(&seed, &art, &pay, "L", &sib);
    let pins = vec![pk_hex];
    let base_bytes = serde_json::to_vec(&base).unwrap();

    assert!(verify_rekor_bundle("p", "1.0.0", &base_bytes, "", &pay, &pins).is_err());
    assert!(verify_rekor_bundle("p", "1.0.0", &base_bytes, &art, "", &pins).is_err());
    assert!(verify_rekor_bundle("p", "1.0.0", b"{invalid", &art, &pay, &pins).is_err());
    assert!(verify_rekor_bundle("p", "1.0.0", &base_bytes, &art, &pay, &[String::new()]).is_err());

    let mut b = base.clone();
    b.log_id = "z".repeat(64);
    assert_rekor_err(&b, &art, &pay, &pins);
    b.log_id = "a".repeat(63);
    assert_rekor_err(&b, &art, &pay, &pins);

    let mut b = base.clone();
    b.artifact_sha256 = sha256_hex(b"wrong");
    assert_rekor_err(&b, &art, &pay, &pins);

    let mut b = base.clone();
    b.payload_sha256 = sha256_hex(b"wrong");
    assert_rekor_err(&b, &art, &pay, &pins);

    let mut b = base.clone();
    b.leaf_hash = sha256_hex(b"wrong-leaf");
    assert_rekor_err(&b, &art, &pay, &pins);

    let mut b = base.clone();
    b.hashes = vec![format!("X:{sib}")];
    assert_rekor_err(&b, &art, &pay, &pins);
    b.hashes = vec!["L:nothex".into()];
    assert_rekor_err(&b, &art, &pay, &pins);

    let mut b = base.clone();
    b.root_hash = sha256_hex(b"wrong-root");
    assert_rekor_err(&b, &art, &pay, &pins);

    let mut b = base.clone();
    b.rekor_public_key = format!("g{}", "0".repeat(63));
    assert_rekor_err(&b, &art, &pay, &pins);

    let mut b = base;
    b.signed_entry_timestamp = format!("0g{}", "0".repeat(126));
    assert_rekor_err(&b, &art, &pay, &pins);
}

#[test]
fn protocol_registry_routing_keyring_and_merge_options() {
    let mut regs: BTreeMap<String, RegistrySpec> = BTreeMap::new();
    regs.insert(
        "default".into(),
        RegistrySpec::Url("https://def.example".into()),
    );
    regs.insert(
        "acme".into(),
        RegistrySpec::Config(Box::new(RegistryConfig {
            url: "https://acme.example".into(),
            scope: Some("@acme".into()),
            ..RegistryConfig::default()
        })),
    );
    regs.insert(
        "unscoped".into(),
        RegistrySpec::Config(Box::new(RegistryConfig {
            url: "https://unscoped.example".into(),
            scope: Some("acme".into()),
            ..RegistryConfig::default()
        })),
    );

    assert!(resolve_registry_for_dep("foo", Some("missing"), &regs).is_err());
    let (r1, _) = resolve_registry_for_dep("@acme/lib", None, &regs).expect("scoped");
    assert_eq!(r1, "acme");
    // Unscoped `acme/lib` (missing `@`) must fall back to default.
    let (r2, _) = resolve_registry_for_dep("acme/lib", None, &regs).expect("unscoped fallback");
    assert_eq!(r2, "default");
    // Unknown scope `@other/lib` must fall back to default.
    let (r3, _) = resolve_registry_for_dep("@other/lib", None, &regs).expect("other fallback");
    assert_eq!(r3, "default");

    assert!(resolve_keyring_token("").is_none());
    assert!(resolve_keyring_token("a/b").is_none());
    assert!(resolve_keyring_token("a\\b").is_none());
    assert!(resolve_keyring_token("a..b").is_none());

    let mut base_opts = FetchOptions::default();
    base_opts.auth.insert(
        "corp".into(),
        AuthEnvConfig {
            token_env: Some("OLD_TOK".into()),
            ssh_key_env: Some("SSH_KEY".into()),
            ..AuthEnvConfig::default()
        },
    );
    let reg_cfg = RegistryConfig {
        url: "https://corp.example".into(),
        token_env: Some("NEW_TOK".into()),
        tls_cert_env: Some("CERT".into()),
        tls_key_env: Some("KEY".into()),
        tls_ca_env: Some("CA".into()),
        ..RegistryConfig::default()
    };
    let merged = merge_registry_fetch_options("corp", &reg_cfg, &base_opts);
    let auth = merged.auth.get("corp").expect("merged auth present");
    assert_eq!(auth.token_env.as_deref(), Some("NEW_TOK"));
    assert_eq!(auth.ssh_key_env.as_deref(), Some("SSH_KEY"));
    assert_eq!(auth.tls_cert_env.as_deref(), Some("CERT"));
    assert_eq!(auth.tls_key_env.as_deref(), Some("KEY"));
    assert_eq!(auth.tls_ca_env.as_deref(), Some("CA"));
}

#[test]
fn protocol_hydrate_from_mirror_tarball_paths() {
    let ws = TempWorkspace::new("pkg-mirror-mut");
    let cache_dir = ws.path().join("cache");
    std::fs::create_dir_all(&cache_dir).expect("mkdir cache");
    let reg_cfg = RegistryConfig {
        url: "https://mirror.example".into(),
        ..RegistryConfig::default()
    };

    // Missing tarball -> Err.
    assert!(
        hydrate_from_mirror_tarball(
            "demo",
            "1.0.0",
            &ws.path().join("missing.tar.gz"),
            &reg_cfg,
            &cache_dir
        )
        .is_err()
    );

    // Corrupt tarball -> Err.
    let corrupt = ws.write_file("corrupt.tar.gz", "not a gzip archive");
    assert!(hydrate_from_mirror_tarball("demo", "1.0.0", &corrupt, &reg_cfg, &cache_dir).is_err());

    // Build a valid inner artifact.tar.gz and outer mirror.tar.gz via system tar.
    let pkg_src = ws.path().join("pkg_src");
    std::fs::create_dir_all(&pkg_src).expect("mkdir pkg_src");
    std::fs::write(pkg_src.join("README.txt"), "hello mirror").expect("write readme");

    let mirror_tree = ws.path().join("mirror_tree");
    let rel_dir = mirror_tree.join("demo").join("1.0.0");
    std::fs::create_dir_all(&rel_dir).expect("mkdir rel_dir");
    let inner_tar = rel_dir.join("artifact.tar.gz");
    let st1 = Command::new("tar")
        .args([
            "-czf",
            inner_tar.to_str().unwrap(),
            "-C",
            pkg_src.to_str().unwrap(),
            ".",
        ])
        .status()
        .expect("run tar inner");
    assert!(st1.success());

    let outer_tar = ws.path().join("mirror.tar.gz");
    let st2 = Command::new("tar")
        .args([
            "-czf",
            outer_tar.to_str().unwrap(),
            "-C",
            mirror_tree.to_str().unwrap(),
            ".",
        ])
        .status()
        .expect("run tar outer");
    assert!(st2.success());

    let fetched = hydrate_from_mirror_tarball("demo", "1.0.0", &outer_tar, &reg_cfg, &cache_dir)
        .expect("valid mirror hydration");
    assert!(fetched.root_dir.join("README.txt").is_file());
    assert_eq!(fetched.tree_sha256.len(), 64);

    // Requesting a different version missing from mirror -> Err.
    assert!(
        hydrate_from_mirror_tarball("demo", "2.0.0", &outer_tar, &reg_cfg, &cache_dir).is_err()
    );
}

#[test]
fn signature_v2_v3_and_error_branches() {
    let archive = b"release-archive-bytes";
    let art_sha = sha256_hex(archive);
    let tree_sha = sha256_hex(b"tree");
    let api_sha = sha256_hex(b"api");
    let sbom_sha = sha256_hex(b"sbom");

    let p2 = canonical_release_payload("demo", "1.0.0", &art_sha, &tree_sha, &api_sha, &sbom_sha);
    let p3 = payload_v3("demo", "1.0.0", &art_sha, &tree_sha, &api_sha, &sbom_sha);
    assert!(p2.starts_with("prpl-release-v2\n"));
    assert!(p3.starts_with("prpl-release-v3\n"));

    // Invalid JSON.
    assert!(verify_release_signature("demo", "1.0.0", archive, b"{bad", None, false).is_err());

    // Valid sha256-digest v2 release (kills must_be_ed25519 -> true and is_v3 provenance -> true).
    let p2_sha = sha256_hex(p2.as_bytes());
    let doc_sha = json!({
        "name": "demo",
        "version": "1.0.0",
        "archive_sha256": art_sha,
        "tree_sha256": tree_sha,
        "api_sha256": api_sha,
        "sbom_sha256": sbom_sha,
        "payload_sha256": p2_sha,
        "algorithm": "sha256-digest",
        "signature": p2_sha,
    });
    let v_sha = verify_release_signature(
        "demo",
        "1.0.0",
        archive,
        &serde_json::to_vec(&doc_sha).unwrap(),
        None,
        false,
    )
    .expect("valid sha256-digest");
    assert!(
        v_sha
            .provenance
            .starts_with("prpl-release-v2:sha256-digest:")
    );

    let raw_sha = serde_json::to_vec(&doc_sha).unwrap();
    assert!(verify_release_signature("other", "1.0.0", archive, &raw_sha, None, false).is_err());
    assert!(verify_release_signature("demo", "2.0.0", archive, &raw_sha, None, false).is_err());

    let mut bad_psha = doc_sha.clone();
    bad_psha["payload_sha256"] = json!(sha256_hex(b"tampered"));
    let raw_bad = serde_json::to_vec(&bad_psha).unwrap();
    assert!(verify_release_signature("demo", "1.0.0", archive, &raw_bad, None, false).is_err());

    let mut doc_hmac = doc_sha;
    doc_hmac["algorithm"] = json!("hmac-sha256");
    let raw_hmac = serde_json::to_vec(&doc_hmac).unwrap();
    assert!(
        verify_release_signature_with_hmac_key(
            "demo",
            "1.0.0",
            archive,
            &raw_hmac,
            None,
            true,
            Some(b"secret"),
        )
        .is_err()
    );
}

#[test]
fn signature_v3_ed25519_and_invalid_hex_nibbles() {
    let archive = b"release-archive-bytes";
    let art_sha = sha256_hex(archive);
    let tree_sha = sha256_hex(b"tree");
    let api_sha = sha256_hex(b"api");
    let sbom_sha = sha256_hex(b"sbom");
    let p3 = payload_v3("demo", "1.0.0", &art_sha, &tree_sha, &api_sha, &sbom_sha);

    // format_version = prpl-release-v3 with ed25519 uses v3 payload.
    let seed = [0x66u8; 32];
    let pk_hex = to_hex(&ed25519_public_from_seed(&seed));
    let ed_sig_v3 = ed25519_sign(&seed, p3.as_bytes());
    let doc_v3_ed = json!({
        "format_version": "prpl-release-v3",
        "name": "demo",
        "version": "1.0.0",
        "archive_sha256": art_sha,
        "tree_sha256": tree_sha,
        "api_sha256": api_sha,
        "sbom_sha256": sbom_sha,
        "payload_sha256": sha256_hex(p3.as_bytes()),
        "algorithm": "ed25519",
        "public_key": pk_hex,
        "signature": to_hex(&ed_sig_v3),
    });
    let v_ed = verify_release_signature(
        "demo",
        "1.0.0",
        archive,
        &serde_json::to_vec(&doc_v3_ed).unwrap(),
        None,
        false,
    )
    .expect("v3 ed25519 valid");
    assert!(v_ed.provenance.starts_with("prpl-release-v3:ed25519:"));

    // Invalid hex nibbles (hi and lo) in ed25519 public_key.
    let mut bad_hi = doc_v3_ed.clone();
    bad_hi["public_key"] = json!(format!("g{}", "0".repeat(63)));
    assert!(
        verify_release_signature(
            "demo",
            "1.0.0",
            archive,
            &serde_json::to_vec(&bad_hi).unwrap(),
            None,
            false
        )
        .is_err()
    );
    let mut bad_lo = doc_v3_ed;
    bad_lo["public_key"] = json!(format!("0g{}", "0".repeat(62)));
    assert!(
        verify_release_signature(
            "demo",
            "1.0.0",
            archive,
            &serde_json::to_vec(&bad_lo).unwrap(),
            None,
            false
        )
        .is_err()
    );
}

#[test]
fn signature_pqc_unpinned_and_bad_pqc_alg() {
    let archive = b"pqc-release-bytes";
    let art_sha = sha256_hex(archive);
    let tree_sha = sha256_hex(b"tree");
    let api_sha = sha256_hex(b"api");
    let sbom_sha = sha256_hex(b"sbom");
    let p3 = payload_v3("demo", "1.0.0", &art_sha, &tree_sha, &api_sha, &sbom_sha);
    let p3_sha = sha256_hex(p3.as_bytes());

    // Pure ML-DSA-87 with require_ed25519=false, trusted_pubkeys=None, format_version=None.
    let (mldsa_pub, mldsa_sec) = mldsa87_keygen(&[0x71u8; 32]);
    let pq_sig = mldsa87_sign_ctx(&mldsa_sec, p3.as_bytes(), RELEASE_V3_CTX).expect("mldsa sign");
    let doc_mldsa = json!({
        "name": "demo",
        "version": "1.0.0",
        "archive_sha256": art_sha,
        "tree_sha256": tree_sha,
        "api_sha256": api_sha,
        "sbom_sha256": sbom_sha,
        "payload_sha256": p3_sha,
        "algorithm": "mldsa87",
        "public_key": to_hex(&mldsa_pub),
        "signature": to_hex(&pq_sig),
    });
    verify_release_signature(
        "demo",
        "1.0.0",
        archive,
        &serde_json::to_vec(&doc_mldsa).unwrap(),
        None,
        false,
    )
    .expect("unpinned mldsa87 allowed when not required");

    // Pure LMS-SHA256/192 with require_ed25519=false, trusted_pubkeys=None.
    let lms_seed = [0x72u8; 32];
    let lms_i = [0x73u8; 16];
    let (lms_pub, lms_tree) = lms_sha256_192_keygen(&lms_seed, &lms_i);
    let lms_sig = lms_sha256_192_sign(
        &lms_seed,
        &lms_i,
        &lms_tree,
        0,
        &[0x74u8; 24],
        p3.as_bytes(),
    );
    let doc_lms = json!({
        "name": "demo",
        "version": "1.0.0",
        "archive_sha256": art_sha,
        "tree_sha256": tree_sha,
        "api_sha256": api_sha,
        "sbom_sha256": sbom_sha,
        "payload_sha256": p3_sha,
        "algorithm": "lms-sha256-192",
        "public_key": to_hex(&lms_pub),
        "signature": to_hex(&lms_sig),
    });
    verify_release_signature(
        "demo",
        "1.0.0",
        archive,
        &serde_json::to_vec(&doc_lms).unwrap(),
        None,
        false,
    )
    .expect("unpinned lms allowed when not required");
}

#[test]
fn signature_dual_pqc_rejects_unsupported_alg() {
    let archive = b"pqc-release-bytes";
    let art_sha = sha256_hex(archive);
    let tree_sha = sha256_hex(b"tree");
    let api_sha = sha256_hex(b"api");
    let sbom_sha = sha256_hex(b"sbom");
    let p3 = payload_v3("demo", "1.0.0", &art_sha, &tree_sha, &api_sha, &sbom_sha);
    let p3_sha = sha256_hex(p3.as_bytes());
    let (mldsa_pub, mldsa_sec) = mldsa87_keygen(&[0x71u8; 32]);
    let pq_sig = mldsa87_sign_ctx(&mldsa_sec, p3.as_bytes(), RELEASE_V3_CTX).expect("mldsa sign");

    // Dual ed25519+mldsa87 with unsupported pqc_algorithm rejected.
    let seed = [0x74u8; 32];
    let doc_bad_pqc = json!({
        "format_version": "prpl-release-v3",
        "name": "demo",
        "version": "1.0.0",
        "archive_sha256": art_sha,
        "tree_sha256": tree_sha,
        "api_sha256": api_sha,
        "sbom_sha256": sbom_sha,
        "payload_sha256": p3_sha,
        "algorithm": "ed25519+mldsa87",
        "public_key": to_hex(&ed25519_public_from_seed(&seed)),
        "signature": to_hex(&ed25519_sign(&seed, p3.as_bytes())),
        "pqc_algorithm": "falcon-512",
        "pqc_public_key": to_hex(&mldsa_pub),
        "pqc_signature": to_hex(&pq_sig),
    });
    assert!(
        verify_release_signature(
            "demo",
            "1.0.0",
            archive,
            &serde_json::to_vec(&doc_bad_pqc).unwrap(),
            None,
            false,
        )
        .is_err()
    );
}
