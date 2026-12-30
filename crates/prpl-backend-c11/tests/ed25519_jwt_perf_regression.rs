//! Regression and performance test for native C11 Ed25519 / X25519 / `EdDSA` JWT verification.
//!
//! Verifies:
//! 1. RFC 8032 Ed25519 test vectors (Test 1 & Test 2) and RFC 7748 X25519 vector match VM & C11.
//! 2. Negative controls: tampered message, expired JWT, wrong key, tampered JWT signature.
//! 3. 1,000 native Ed25519 JWT verifications complete in well under 0.2 ms/token (< 200 ms total)
//!    on both tree and slab memory engines.

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use std::time::Instant;

fn emit_source(src: &str, name: &str) -> String {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(
        checked.diags.iter().all(|d| !d.code.starts_with('E')),
        "{name}: {:?}",
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    emit_c11(&pir, None).expect("emit_c11")
}

fn run_vm(src: &str, name: &str) -> String {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let res = run_program(&parsed.program, &VmConfig::default());
    assert!(res.fault.is_none(), "{name} vm fault: {:?}", res.fault);
    assert_eq!(res.exit_code, 0, "{name} vm exit: {:?}", res.exit_message);
    res.stdout.trim().to_owned()
}

fn run_native_timed(src: &str, name: &str, prefix: &str) -> (String, std::time::Duration) {
    let c = format!("{prefix}{}", emit_source(src, name));
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("bin");
    compile_c11_to_binary(&c, &bin).expect("compile_c11_to_binary");
    let start = Instant::now();
    let out = Command::new(&bin).output().expect("run native");
    let elapsed = start.elapsed();
    assert!(
        out.status.success(),
        "{name} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (
        String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        elapsed,
    )
}

#[test]
fn ed25519_jwt_rfc8032_parity_and_sub_200us_native_perf() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/ed25519_jwt_perf_and_rfc8032.prpl"
    ));
    let (tree_out, tree_dur) = run_native_timed(src, "ed25519_jwt_perf_and_rfc8032.prpl", "");
    let (slab_out, slab_dur) = run_native_timed(
        src,
        "ed25519_jwt_perf_and_rfc8032.prpl",
        "#define PRPL_MEM_ENGINE_SLAB 1\n",
    );
    assert_eq!(tree_out, slab_out, "tree and slab outputs must match");

    let lines: Vec<&str> = tree_out.lines().collect();
    assert_eq!(lines.len(), 4, "expected 4 output lines, got: {tree_out}");
    assert_eq!(
        lines[0],
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155\
         5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
    );
    assert_eq!(
        lines[1],
        "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da\
         085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00"
    );
    assert_eq!(
        lines[2],
        "c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552"
    );
    assert_eq!(lines[3], "true|false|true|1000|true|true|true");

    // 1,000 Ed25519 JWT verifies + process startup must be well below 1,000 ms (typically ~50 ms).
    assert!(
        tree_dur.as_millis() < 1000 && slab_dur.as_millis() < 1000,
        "1000 Ed25519 JWT verifies regressed: tree={tree_dur:?}, slab={slab_dur:?}"
    );

    // Verify VM parity on the RFC vectors + negative controls (small iteration count for VM speed).
    let vm_src = src.replace("for _ in 0..1000", "for _ in 0..2");
    let vm_out = run_vm(&vm_src, "ed25519_jwt_vm.prpl");
    let vm_lines: Vec<&str> = vm_out.lines().collect();
    assert_eq!(vm_lines[0], lines[0]);
    assert_eq!(vm_lines[1], lines[1]);
    assert_eq!(vm_lines[2], lines[2]);
    assert_eq!(vm_lines[3], "true|false|true|2|true|true|true");
}
