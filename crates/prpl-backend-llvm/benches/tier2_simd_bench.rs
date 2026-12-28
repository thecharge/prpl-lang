//! Measure fresh VM execution, native process lifetime, and the packed kernel separately.
#![allow(missing_docs)]

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use prpl_backend::toolchain;
use prpl_backend_c11::emit_c11;
use prpl_backend_llvm::{LlvmOptConfig, compile_native_o3_simd};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use tempfile::tempdir;

const WORKLOAD: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/prpl/crates/prpl-backend-llvm/tier2_simd_bench_workload.prpl"
));

fn timed_kernel(bin: &Path, calls: u64, expected: i64) -> Duration {
    let output = Command::new(bin).arg(calls.to_string()).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let line = std::str::from_utf8(&output.stdout).unwrap().trim();
    let (result, nanos) = line.split_once(' ').unwrap();
    assert_eq!(result.parse::<i64>().unwrap(), expected);
    Duration::from_nanos(nanos.parse().unwrap())
}

fn bench_tier2_vs_vm(c: &mut Criterion) {
    let parsed = parse(WORKLOAD, "bench.prpl");
    let empty = parse("", "startup.prpl");
    let checked = check_program(&parsed.program, "bench.prpl");
    assert!(
        parsed.diags.is_empty() && checked.diags.is_empty(),
        "{:?} {:?}",
        parsed.diags,
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    let dir = tempdir().expect("tmp");
    let bin = dir.path().join("tier2");
    let kernel = dir.path().join("packed");
    let opts = LlvmOptConfig::default();
    compile_native_o3_simd(&pir, &bin, &opts).expect("compile tier2");
    let (optimized, _) = prpl_opt::optimize_pir(&pir).unwrap();
    fs::write(
        dir.path().join("generated.c"),
        emit_c11(&optimized, None).unwrap(),
    )
    .unwrap();
    fs::write(
        dir.path().join("packed_time.c"),
        include_bytes!("packed_time.c"),
    )
    .unwrap();
    let status = toolchain::command("zig")
        .unwrap()
        .arg("cc")
        .args(opts.native_flags())
        .arg(dir.path().join("packed_time.c"))
        .arg("-lm")
        .arg("-o")
        .arg(&kernel)
        .status()
        .unwrap();
    assert!(status.success());
    let expected = (0_i64..20001)
        .map(|i| (i % 251 - 125) * (i % 241 - 120))
        .sum::<i64>();
    let oracle = format!("{expected}\n");
    let vm = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(vm.exit_code, 0, "{}", vm.stderr);
    assert_eq!(vm.stdout, oracle);
    let native = Command::new(&bin).output().unwrap();
    assert!(native.status.success(), "{native:?}");
    assert_eq!(native.stdout, oracle.as_bytes());
    assert!(!timed_kernel(&kernel, 16, expected).is_zero());

    let mut group = c.benchmark_group("vm_fresh");
    group.sample_size(10);
    group.bench_function("startup", |b| {
        b.iter(|| run_program(&empty.program, &VmConfig::default()));
    });
    group.bench_function("build_vectors_and_dot", |b| {
        b.iter(|| run_program(&parsed.program, &VmConfig::default()));
    });
    group.finish();

    c.bench_function("llvm_process/build_vectors_and_dot", |b| {
        b.iter(|| {
            let out = Command::new(&bin).output().expect("exec");
            assert!(out.status.success());
            out
        });
    });
    let mut group = c.benchmark_group("llvm_kernel");
    group.throughput(Throughput::Elements(20001));
    group.bench_function("packed_i8_dot", |b| {
        b.iter_custom(|calls| timed_kernel(&kernel, calls, expected));
    });
    group.finish();
}

criterion_group!(benches, bench_tier2_vs_vm);
criterion_main!(benches);
