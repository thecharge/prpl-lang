//! Criterion benchmark suite verifying Tier-2 LLVM `-O3` + LTO + SIMD speedup
//! over Tier-0 `prpl-vm` on numeric/array loops (`Task 11.3`, `R-BLD-5`).

#![allow(missing_docs)]

use criterion::{Criterion, criterion_group, criterion_main};
use prpl_backend_llvm::{LlvmOptConfig, compile_native_o3_simd};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use tempfile::tempdir;

const WORKLOAD: &str = r#"
let mut acc = 0
for i in 1..20001 {
    acc += i * 3 + 1
}
print("acc={acc}")
"#;

fn bench_tier2_vs_vm(c: &mut Criterion) {
    let parsed = parse(WORKLOAD, "bench.prpl");
    let checked = check_program(&parsed.program, "bench.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let dir = tempdir().expect("tmp");
    let bin = dir.path().join("tier2_o3_simd");
    compile_native_o3_simd(&pir, &bin, &LlvmOptConfig::default()).expect("compile tier2");

    // Verify bit-identical output before benchmarking
    let vm_out = run_program(&parsed.program, &VmConfig::default());
    let bin_out = Command::new(&bin).output().expect("run tier2");
    assert_eq!(String::from_utf8_lossy(&bin_out.stdout), vm_out.stdout);

    let mut group = c.benchmark_group("tier2_o3_simd_vs_vm");
    group.sample_size(10);
    group.bench_function("prpl_vm_tier0", |b| {
        b.iter(|| {
            let res = run_program(&parsed.program, &VmConfig::default());
            assert_eq!(res.exit_code, 0);
        });
    });
    group.bench_function("llvm_tier2_o3_lto_simd", |b| {
        b.iter(|| {
            let out = Command::new(&bin).output().expect("exec");
            assert!(out.status.success());
        });
    });
    group.finish();
}

criterion_group!(benches, bench_tier2_vs_vm);
criterion_main!(benches);
