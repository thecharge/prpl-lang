//! Integration tests for v1.0.0-alpha.8.9 CLI fixes (P0-4, P1-1, P1-2, P1-4).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

fn run_prpl(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_prpl"))
        .current_dir(cwd)
        .env(prpl_constants::env::NO_CACHE, "1")
        .args(args)
        .output()
        .expect("run prpl")
}

#[test]
fn p0_4_gateway_builds_static_musl_without_glibc_bloat() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gw_src = repo_root().join("examples/gateway/server.prpl");
    let out_default = dir.path().join("gateway_default");
    let res = run_prpl(
        dir.path(),
        &[
            "build",
            gw_src.to_str().unwrap(),
            "-o",
            out_default.to_str().unwrap(),
        ],
    );
    assert!(
        res.status.success(),
        "default gateway build failed: {}",
        String::from_utf8_lossy(&res.stderr)
    );
    let receipt_path = format!("{}.capabilities.json", out_default.display());
    let receipt: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&receipt_path).expect("receipt"))
            .expect("valid receipt json");
    if cfg!(target_os = "linux") {
        assert_eq!(
            receipt["libc"], "musl",
            "default gateway must stay static musl"
        );
        assert_eq!(receipt["tls_provider"], "none");
    }

    let out_musl = dir.path().join("gateway_musl_none");
    let res_musl = run_prpl(
        dir.path(),
        &[
            "build",
            "--target",
            "x86_64-linux-musl",
            "--tls",
            "none",
            gw_src.to_str().unwrap(),
            "-o",
            out_musl.to_str().unwrap(),
        ],
    );
    assert!(
        res_musl.status.success(),
        "--target x86_64-linux-musl --tls none must succeed on conditional-TLS gateway: {}",
        String::from_utf8_lossy(&res_musl.stderr)
    );
}

#[test]
fn p1_1_hdl_backend_emits_sv_and_sby_and_fails_closed_on_hdl005() {
    let dir = tempfile::tempdir().expect("tempdir");
    let ctrl = repo_root().join("examples/fpga_hdl/controller.prpl");
    let sv_out = dir.path().join("controller.sv");
    let res = run_prpl(
        dir.path(),
        &[
            "build",
            "--backend",
            "hdl",
            ctrl.to_str().unwrap(),
            "-o",
            sv_out.to_str().unwrap(),
        ],
    );
    assert!(
        res.status.success(),
        "hdl build failed: {}",
        String::from_utf8_lossy(&res.stderr)
    );
    let sv = std::fs::read_to_string(&sv_out).expect("read controller.sv");
    assert!(sv.contains("module controller"), "missing module header");
    let sby_out = dir.path().join("controller.sby");
    assert!(
        sby_out.is_file(),
        "expected sibling controller.sby for prove blocks"
    );
    let sby = std::fs::read_to_string(&sby_out).expect("read controller.sby");
    assert!(sby.contains("controller.sv"));

    let bad_src = dir.path().join("bad_hdl.prpl");
    std::fs::write(&bad_src, "use `std/http`\nfn f(): int { return 1 }\n")
        .expect("write bad_hdl.prpl");
    let bad = run_prpl(
        dir.path(),
        &[
            "build",
            "--backend",
            "hdl",
            bad_src.to_str().unwrap(),
            "-o",
            dir.path().join("bad.sv").to_str().unwrap(),
        ],
    );
    assert_eq!(bad.status.code(), Some(3));
    let err = String::from_utf8_lossy(&bad.stderr);
    assert!(err.contains("HDL005"), "expected HDL005, got: {err}");
}

#[test]
fn p1_2_sec_cbom_uses_ast_ignores_comments_and_fails_closed_on_findings() {
    let dir = tempfile::tempdir().expect("tempdir");
    let clean = dir.path().join("clean.prpl");
    let clean_lines = [
        "// mlkem1024_keygen mldsa87_keygen sha256 blake3 https://comment.only",
        "use `std/crypto`",
        "use `std/pqc`",
        "fn main(): int {",
        "    let a = crypto.sha256(`hi`)",
        "    let b = crypto.blake3(`hi`)",
        "    let c = crypto.pbkdf2(`pw`, `salt`, 1000)",
        "    let d = crypto.chacha20_poly1305_encrypt(`k`, `n`, `m`, ``)",
        "    let e = crypto.aes256_gcm_encrypt(`k`, `n`, `m`, ``)",
        "    let k = pqc.mlkem1024_keygen(`00`, `11`) or { ek: ``, dk: `` }",
        "    let s = pqc.mldsa87_keygen(`22`) or { pk: ``, sk: `` }",
        "    let h = pqc.slh_dsa_256f_keygen(`01`, `02`, `03`) or { pk: ``, sk: `` }",
        "    let l = pqc.lms_sha256_192_verify(`aa`, `m`, `bb`) or false",
        "    return 0",
        "}",
    ];
    std::fs::write(&clean, clean_lines.join("\n") + "\n").expect("write clean.prpl");

    let cbom_path = dir.path().join("sec.cdx.json");
    let res = run_prpl(
        dir.path(),
        &[
            "sec",
            "--cbom",
            cbom_path.to_str().unwrap(),
            clean.to_str().unwrap(),
        ],
    );
    assert!(
        res.status.success(),
        "sec --cbom failed on clean file: {}",
        String::from_utf8_lossy(&res.stderr)
    );
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&cbom_path).expect("read cbom"))
            .expect("valid json");
    let bom_refs: BTreeSet<&str> = doc["components"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["bom-ref"].as_str())
        .collect();
    for expected in [
        "crypto/sha-256",
        "crypto/blake3",
        "crypto/pbkdf2",
        "crypto/chacha20-poly1305",
        "crypto/aes-256-gcm",
        "crypto/ml-kem-1024",
        "crypto/ml-dsa-87",
        "crypto/slh-dsa-shake-256f",
        "crypto/lms-sha256-192",
    ] {
        assert!(
            bom_refs.contains(expected),
            "missing {expected} in {bom_refs:?}"
        );
    }
    assert!(
        !bom_refs.contains("protocol/tls"),
        "comment-only https:// must NOT produce protocol/tls: {bom_refs:?}"
    );
}

#[test]
fn p1_2_sec_cbom_ignores_comments_and_fails_closed_on_weak_crypto() {
    let dir = tempfile::tempdir().expect("tempdir");
    // Comment-only file must produce 0 components.
    let comment_only = dir.path().join("comments.prpl");
    std::fs::write(
        &comment_only,
        "// mlkem1024_keygen sha256 ed25519_keygen https://fake.example\nfn main(): int { return 0 }\n",
    )
    .expect("write comments.prpl");
    let empty_cbom = dir.path().join("empty.cdx.json");
    let res_empty = run_prpl(
        dir.path(),
        &[
            "sec",
            "--cbom",
            empty_cbom.to_str().unwrap(),
            comment_only.to_str().unwrap(),
        ],
    );
    assert!(res_empty.status.success());
    let empty_doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&empty_cbom).expect("read")).unwrap();
    assert!(
        empty_doc["components"].as_array().unwrap().is_empty(),
        "comments must never trigger CBOM assets"
    );

    // Weak crypto finding must cause sec --cbom to return non-zero.
    let weak = dir.path().join("weak.prpl");
    std::fs::write(
        &weak,
        "use `std/crypto`\nfn main(): int { let h = crypto.md5(`x`)\n return 0 }\n",
    )
    .expect("write weak.prpl");
    let weak_cbom = dir.path().join("weak.cdx.json");
    let res_weak = run_prpl(
        dir.path(),
        &[
            "sec",
            "--cbom",
            weak_cbom.to_str().unwrap(),
            weak.to_str().unwrap(),
        ],
    );
    assert_eq!(
        res_weak.status.code(),
        Some(1),
        "sec --cbom must fail closed on security findings"
    );
}

#[test]
fn p1_4_fips_profiles_and_ota_update_fail_closed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let ok_src = dir.path().join("ok.prpl");
    std::fs::write(&ok_src, "fn main(): int { return 0 }\n").expect("write ok.prpl");

    let fips_none = run_prpl(
        dir.path(),
        &[
            "build",
            "--fips",
            "--tls",
            "none",
            ok_src.to_str().unwrap(),
            "-o",
            dir.path().join("out").to_str().unwrap(),
        ],
    );
    assert_eq!(fips_none.status.code(), Some(3));

    let env_fips_none = Command::new(env!("CARGO_BIN_EXE_prpl"))
        .current_dir(dir.path())
        .env(prpl_constants::env::NO_CACHE, "1")
        .env(prpl_constants::env::FIPS, "1")
        .args(["build", "--tls", "none", ok_src.to_str().unwrap()])
        .output()
        .expect("run env fips");
    assert_eq!(env_fips_none.status.code(), Some(3));

    // --profile pqc-cnsa2 rejects standalone Ed25519 on check.
    let ed_src = dir.path().join("ed.prpl");
    std::fs::write(
        &ed_src,
        "use `std/crypto`\nfn main(): int {\n    let k = crypto.ed25519_keygen() or { pk: ``, sk: `` }\n    return 0\n}\n",
    )
    .expect("write ed.prpl");
    let cnsa = run_prpl(
        dir.path(),
        &["check", "--profile", "pqc-cnsa2", ed_src.to_str().unwrap()],
    );
    assert_eq!(cnsa.status.code(), Some(3));

    // prpl update rejects tampered OTA bundle.
    let bad_bundle = prpl_query::ota_safety::OtaBundleManifest {
        bundle_id: "tampered".to_owned(),
        version: "9.9.9".to_owned(),
        target_abi_version: 1,
        required_capabilities: BTreeSet::from(["exec".to_owned()]),
        payload_sha256: "a".repeat(64),
        slsa_provenance_sha256: "b".repeat(64),
        ed25519_pubkey_hex: "0".repeat(64),
        ed25519_sig_hex: "0".repeat(128),
    };
    let bundle_path = dir.path().join("bad_ota.json");
    std::fs::write(
        &bundle_path,
        serde_json::to_string_pretty(&bad_bundle).unwrap(),
    )
    .unwrap();
    let upd = run_prpl(
        dir.path(),
        &[
            "update",
            "--verify",
            bundle_path.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(upd.status.code(), Some(1));
}

#[test]
fn bug5_pqc_cnsa2_flags_sha256_and_var_bindings_and_fips_profile_valid() {
    let dir = tempfile::tempdir().expect("tempdir");

    // --profile pqc-cnsa2 must flag crypto.sha256 (CNSA 2.0 requires SHA-384+).
    let sha_src = dir.path().join("sha256_cnsa2.prpl");
    std::fs::write(
        &sha_src,
        "use `std/crypto`\nfn main(): int {\n    let h = crypto.sha256(`data`)\n    return 0\n}\n",
    )
    .expect("write sha256_cnsa2.prpl");
    let sha_res = run_prpl(
        dir.path(),
        &["check", "--profile", "pqc-cnsa2", sha_src.to_str().unwrap()],
    );
    assert_eq!(
        sha_res.status.code(),
        Some(3),
        "pqc-cnsa2 must reject crypto.sha256: {}",
        String::from_utf8_lossy(&sha_res.stderr)
    );

    // --profile pqc-cnsa2 must flag variable string bindings like `let alg = "rsa"`.
    let var_src = dir.path().join("var_rsa_cnsa2.prpl");
    std::fs::write(
        &var_src,
        "fn main(): int {\n    let alg = `rsa`\n    print(alg)\n    return 0\n}\n",
    )
    .expect("write var_rsa_cnsa2.prpl");
    let var_res = run_prpl(
        dir.path(),
        &["check", "--profile", "pqc-cnsa2", var_src.to_str().unwrap()],
    );
    assert_eq!(
        var_res.status.code(),
        Some(3),
        "pqc-cnsa2 must reject variable string binding `rsa`: {}",
        String::from_utf8_lossy(&var_res.stderr)
    );

    // `prpl sec --profile fips` must accept `fips` as a valid CLI profile.
    let ok_src = dir.path().join("ok_fips.prpl");
    std::fs::write(&ok_src, "fn main(): int { return 0 }\n").expect("write ok_fips.prpl");
    let fips_sec = run_prpl(
        dir.path(),
        &["sec", "--profile", "fips", ok_src.to_str().unwrap()],
    );
    assert!(
        fips_sec.status.success(),
        "prpl sec --profile fips must succeed on clean file: {}",
        String::from_utf8_lossy(&fips_sec.stderr)
    );
}
