//! Adversarial C11 runtime security hardening tests (Wave 2B-1):
//! - JWT HS256 strict header `alg` validation (rejects `none`, `RS256`, missing `alg`, malformed JSON)
//! - PBKDF2-HMAC-SHA256 64-to-32-bit integer truncation & bounds rejection
//! - `os.run_opts` timeout kills sleeping subprocesses promptly without hanging
//! - Static verification of CNSA 2.0 fail-closed TLS, thread-safe TLS state, FD closing, and zeroization

#![forbid(unsafe_code)]

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_stdlib::crypto::hmac_sha256_bytes;
use prpl_syntax::parse;
use std::process::Command;
use std::time::{Duration, Instant};

fn run_c11(src: &str, name: &str) -> String {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(
        checked.diags.iter().all(|d| !d.code.starts_with('E')),
        "{name}: {:?}",
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    let c_src = emit_c11(&pir, None).expect("emit_c11");
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("sec_bin");
    compile_c11_to_binary(&c_src, &bin).expect("compile_c11_to_binary");
    let out = Command::new(&bin).output().expect("run c11 binary");
    assert!(
        out.status.success(),
        "{name} failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn b64url_no_pad(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4).div_ceil(3));
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        }
    }
    out
}

fn forge_jwt(header_json: &str, payload_json: &str, secret: &str) -> String {
    let h64 = b64url_no_pad(header_json.as_bytes());
    let p64 = b64url_no_pad(payload_json.as_bytes());
    let signing_input = format!("{h64}.{p64}");
    let mac = hmac_sha256_bytes(secret.as_bytes(), signing_input.as_bytes());
    let s64 = b64url_no_pad(&mac);
    format!("{signing_input}.{s64}")
}

#[test]
fn jwt_hs256_rejects_non_hs256_and_malformed_headers_with_valid_hmac() {
    let secret = "s3cr3t-hmac-key";
    let payload = r#"{"sub":"admin"}"#;
    let tok_none = forge_jwt(r#"{"alg":"none","typ":"JWT"}"#, payload, secret);
    let tok_rs256 = forge_jwt(r#"{"alg":"RS256","typ":"JWT"}"#, payload, secret);
    let tok_missing = forge_jwt(r#"{"typ":"JWT"}"#, payload, secret);
    let tok_malformed = forge_jwt("{not-valid-json", payload, secret);

    let src = [
        "use `std/crypto`".to_owned(),
        "use `std/json`".to_owned(),
        "fn main() {".to_owned(),
        "    let payload = json.format({ sub: `admin` })".to_owned(),
        format!("    let valid = crypto.jwt_sign_hs256(payload, `{secret}`) or exit `sign`"),
        format!("    let ok = crypto.jwt_verify_hs256(valid, `{secret}`) or `REJECTED`"),
        format!("    let r_none = crypto.jwt_verify_hs256(`{tok_none}`, `{secret}`) or `REJECTED`"),
        format!(
            "    let r_rs256 = crypto.jwt_verify_hs256(`{tok_rs256}`, `{secret}`) or `REJECTED`"
        ),
        format!(
            "    let r_miss = crypto.jwt_verify_hs256(`{tok_missing}`, `{secret}`) or `REJECTED`"
        ),
        format!(
            "    let r_bad = crypto.jwt_verify_hs256(`{tok_malformed}`, `{secret}`) or `REJECTED`"
        ),
        "    print(`valid`, ok)".to_owned(),
        "    print(`none`, r_none)".to_owned(),
        "    print(`rs256`, r_rs256)".to_owned(),
        "    print(`missing`, r_miss)".to_owned(),
        "    print(`malformed`, r_bad)".to_owned(),
        "}".to_owned(),
    ]
    .join("\n");

    let out = run_c11(&src, "jwt_alg_hardening.prpl");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 5, "unexpected output: {out}");
    assert_eq!(lines[0], format!("valid {payload}"));
    assert_eq!(lines[1], "none REJECTED");
    assert_eq!(lines[2], "rs256 REJECTED");
    assert_eq!(lines[3], "missing REJECTED");
    assert_eq!(lines[4], "malformed REJECTED");
}

#[test]
fn pbkdf2_sha256_rejects_64_to_32_bit_truncation_and_out_of_range() {
    let src = [
        "use `std/crypto`",
        "fn main() {",
        "    let r_trunc = crypto.pbkdf2_sha256(`password`, `salt`, 4294967297, 32) or `REJECTED`",
        "    let r_over = crypto.pbkdf2_sha256(`password`, `salt`, 10000001, 32) or `REJECTED`",
        "    let r_dk_trunc = crypto.pbkdf2_sha256(`password`, `salt`, 1, 4294967328) or `REJECTED`",
        "    let r_dk_over = crypto.pbkdf2_sha256(`password`, `salt`, 1, 1025) or `REJECTED`",
        "    let r_ok = crypto.pbkdf2_sha256(`password`, `salt`, 1, 32) or `REJECTED`",
        "    print(`trunc`, r_trunc)",
        "    print(`over`, r_over)",
        "    print(`dk_trunc`, r_dk_trunc)",
        "    print(`dk_over`, r_dk_over)",
        "    print(`ok_len`, len(r_ok))",
        "}",
    ]
    .join("\n");

    let out = run_c11(&src, "pbkdf2_trunc_hardening.prpl");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 5, "unexpected output: {out}");
    assert_eq!(lines[0], "trunc REJECTED");
    assert_eq!(lines[1], "over REJECTED");
    assert_eq!(lines[2], "dk_trunc REJECTED");
    assert_eq!(lines[3], "dk_over REJECTED");
    assert_eq!(lines[4], "ok_len 64");
}

#[cfg(unix)]
#[test]
fn os_run_opts_timeout_kills_sleeping_child_promptly() {
    let src = [
        "use `std/os`",
        "fn main() {",
        "    let r = os.run_opts(`/bin/sh`, [`-c`, `sleep 30`], { timeout_ms: 150 })",
        "    print(`exit`, r.exit)",
        "}",
    ]
    .join("\n");

    let started = Instant::now();
    let out = run_c11(&src, "os_timeout_hardening.prpl");
    let elapsed = started.elapsed();

    assert_eq!(out, "exit -1", "timed-out child must be killed: {out}");
    assert!(
        elapsed < Duration::from_secs(5),
        "os.run_opts hung past timeout_ms=150: elapsed={elapsed:?}"
    );
}

#[test]
fn c11_runtime_static_security_invariants() {
    let http_tls = include_str!("../c_src/http_tls.c");
    assert!(
        http_tls.contains("static _Atomic bool g_prpl_tls_pqc_groups_active"),
        "g_prpl_tls_pqc_groups_active must be _Atomic"
    );
    assert!(
        !http_tls.contains(r#"cnsa2 ? "P-384""#),
        "CNSA 2.0 must fail closed and never silently downgrade to P-384"
    );

    let std_os = include_str!("../c_src/std_os.c");
    assert!(
        std_os.contains("prpl_os_child_close_fds();"),
        "prpl_os_exec_child must close inherited fds >= 3"
    );
    assert!(
        std_os.contains("kill(pid, SIGKILL)"),
        "prpl_os_run_opts_host must SIGKILL timed-out child before waitpid"
    );

    let std_crypto = include_str!("../c_src/std_crypto.c");
    assert!(std_crypto.contains("pv_crypto_zeroize(blk0, sizeof(blk0));"));
    assert!(std_crypto.contains("pv_crypto_zeroize(pt, clen);"));
    assert!(std_crypto.contains("pv_crypto_zeroize(buf, sizeof(buf));"));

    let std_crypto_ext = include_str!("../c_src/std_crypto_ext.c");
    assert!(std_crypto_ext.contains("pv_crypto_jwt_header_is_hs256"));
    assert!(std_crypto_ext.contains("pv_crypto_zeroize(dk, dklen);"));
}
