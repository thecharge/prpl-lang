//! Regression test for high-iteration PBKDF2-HMAC-SHA256 under both tree and slab backends.
//!
//! Ensures `pv_hmac_sha256_raw` / `prpl_crypto_pbkdf2_sha256` use O(1) stack scratch space
//! instead of per-round runtime arena allocations that exhaust the fixed slab capacity (`F008`).

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::process::Command;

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

fn run_native_with_prefix(src: &str, name: &str, prefix: &str) -> String {
    let c = format!("{prefix}{}", emit_source(src, name));
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("bin");
    compile_c11_to_binary(&c, &bin).expect("compile_c11_to_binary");
    let out = Command::new(&bin).output().expect("run native");
    assert!(
        out.status.success(),
        "{name} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn pbkdf2_600k_rounds_passes_on_tree_and_slab_with_exact_parity() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/pbkdf2_high_rounds_slab.prpl"
    ));
    let tree_out = run_native_with_prefix(src, "pbkdf2_high_rounds_slab.prpl", "");
    let slab_out = run_native_with_prefix(
        src,
        "pbkdf2_high_rounds_slab.prpl",
        "#define PRPL_MEM_ENGINE_SLAB 1\n",
    );
    assert_eq!(tree_out, slab_out, "tree and slab outputs must match");
    let lines: Vec<&str> = slab_out.lines().collect();
    assert_eq!(lines.len(), 4, "expected 4 digest lines, got: {slab_out}");
    assert_eq!(
        lines[0],
        "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
    );
    assert_eq!(
        lines[1],
        "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
    );
    assert_eq!(
        lines[2],
        "0c6c66c0dee5e89e7357b6ec0e94c2d9d40fc0e3661ca04266420ef2a61fff8c"
    );
    assert_eq!(
        lines[3].len(),
        80,
        "40-byte derived key must be 80 hex chars"
    );
}
