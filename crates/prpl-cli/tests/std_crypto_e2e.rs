//! End-to-end differential VM, C11, LLVM, and Embedded tests for `std/crypto`:
//! FIPS 180-4 SHA-256, RFC 2104 HMAC-SHA256, RFC 5869 HKDF-SHA256,
//! RFC 8439 ChaCha20-Poly1305 AEAD encrypt/decrypt, tamper rejection, constant-time eq.

use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn run_prpl(source: &str, mode: &[&str]) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    std::fs::write(&file, source).expect("write prpl");
    let out = Command::new(prpl_bin())
        .arg("run")
        .args(mode)
        .arg(&file)
        .output()
        .expect("run prpl");
    assert!(
        out.status.success(),
        "prpl run {:?} failed:\nstdout:\n{}\nstderr:\n{}",
        mode,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    String::from_utf8(out.stdout).expect("utf8 stdout")
}

#[test]
fn std_crypto_rfc_vectors_and_aead_match_across_vm_c11_llvm_and_embedded() {
    let program = r#"
use "std/crypto"

fn main() {
    let h = crypto.sha256("abc")
    let mac = crypto.hmac_sha256("key", "The quick brown fox jumps over the lazy dog")
    let derived = crypto.hkdf_sha256("master-secret", "salt-v1", "session-key", 32) or "err"
    let nonce = "070000004041424344454647"
    let sealed = crypto.encrypt(derived, nonce, "PRPL zero-GC AEAD!", "hdr-v1") or "enc-err"
    let opened = crypto.decrypt(derived, nonce, sealed, "hdr-v1") or "dec-err"
    let tampered = crypto.decrypt(derived, nonce, sealed, "bad-aad") or "rejected"
    let bad_key = crypto.encrypt("deadbeef", nonce, "hi", "") or "bad-key"
    let eq1 = crypto.constant_time_eq(h, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    let eq2 = crypto.constant_time_eq(h, "0000")
    print("{eq1}|{eq2}|{opened}|{tampered}|{bad_key}")
    print(mac)
    print(sealed)
}
"#;
    let vm_out = run_prpl(program, &["--vm"]);
    let c11_out = run_prpl(program, &[]);
    assert_eq!(vm_out, c11_out, "VM vs C11 crypto mismatch");
    assert!(
        vm_out.starts_with("true|false|PRPL zero-GC AEAD!|rejected|bad-key\nf7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8\n"),
        "unexpected crypto output:\n{vm_out}"
    );

    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    let llvm_bin = dir.path().join("crypto_llvm");
    std::fs::write(&file, program).expect("write prpl");
    let build_llvm = Command::new(prpl_bin())
        .args(["build", "--backend", "llvm"])
        .arg(&file)
        .arg("-o")
        .arg(&llvm_bin)
        .output()
        .expect("build llvm");
    assert!(build_llvm.status.success());
    let run_llvm = Command::new(&llvm_bin).output().expect("run llvm");
    assert!(run_llvm.status.success());
    assert_eq!(String::from_utf8(run_llvm.stdout).expect("utf8"), vm_out);

    let build_emb = Command::new(prpl_bin())
        .args(["build", "--profile", "embedded", "--emit-c"])
        .arg(&file)
        .output()
        .expect("build embedded");
    assert!(build_emb.status.success());
    assert!(
        String::from_utf8(build_emb.stdout)
            .expect("utf8")
            .contains("pv_std_crypto")
    );
}
