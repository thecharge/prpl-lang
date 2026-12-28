//! Regression test for alpha.8.8 Task 2.5 (`simd_dot` under `--simd avx512` and `--simd avx2`).

use prpl_backend_llvm::{LlvmOptConfig, SimdIsa, compile_native_o3_simd};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::process::Command;

#[test]
fn task_2_5_dot_i8_compiles_and_runs_under_avx512_and_avx2() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-llvm/alpha88_simd_dot.prpl"
    ));
    let parsed = parse(src, "alpha88_simd_dot.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "alpha88_simd_dot.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let dir = tempfile::tempdir().expect("tempdir");
    for (label, isa) in [("avx512", SimdIsa::Avx512), ("avx2", SimdIsa::Avx2)] {
        let bin = dir.path().join(format!("simd_dot_{label}"));
        let opts = LlvmOptConfig {
            simd_isa: isa,
            ..LlvmOptConfig::default()
        };
        compile_native_o3_simd(&pir, &bin, &opts).unwrap_or_else(|e| panic!("{label}: {e}"));
        let out = Command::new(&bin).output().expect("run simd binary");
        assert!(
            out.status.success(),
            "{label} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "32");
    }
}
