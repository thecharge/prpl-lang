//! Compiles and executes the pure-MIT C11 production runtime (`runtime/c11/`,
//! Tasks 8.1–8.10) under strict ISO C11 (`-Wall -Wextra -Werror`) with
//! ASan+UBSan and `TSan`, plus compiles the CBMC formal harness cleanly.

mod common;
use common::run_cmd_retry;
use std::path::PathBuf;
use std::process::Command;
use tempfile::tempdir;

fn runtime_sources() -> Vec<PathBuf> {
    let rt_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/c11");
    [
        "prpl_owner.c",
        "prpl_tree.c",
        "prpl_slab.c",
        "prpl_mem.c",
        "prpl_sched.c",
        "prpl_sandbox_linux.c",
        "prpl_otel.c",
    ]
    .iter()
    .map(|f| rt_dir.join(f))
    .collect()
}

#[test]
fn libprpl_rt_passes_strict_c11_asan_ubsan_and_cbmc_harness() {
    let rt_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/c11");
    let dir = tempdir().unwrap();

    // 1. Compile and run full C11 runtime test suite under ASan + UBSan
    let bin_asan = dir.path().join("test_rt_asan");
    let mut cmd = Command::new("zig");
    cmd.args([
        "cc",
        "-std=c11",
        "-O2",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-fsanitize=address,undefined",
        "-fno-omit-frame-pointer",
        "-I",
        rt_dir.to_str().unwrap(),
    ]);
    cmd.arg(rt_dir.join("test_runtime.c"));
    for src in runtime_sources() {
        cmd.arg(src);
    }
    cmd.args(["-o", bin_asan.to_str().unwrap(), "-lm", "-lpthread"]);
    let compile = cmd.output().expect("spawn zig cc");
    assert!(
        compile.status.success(),
        "ASan+UBSan compile failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = run_cmd_retry(&mut Command::new(&bin_asan));
    assert!(
        run.status.success(),
        "ASan+UBSan run failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(String::from_utf8_lossy(&run.stdout).contains("ALL PASS"));

    // 2. Compile and run CBMC formal harness natively as sanity check
    let bin_cbmc = dir.path().join("test_cbmc_harness");
    let cbmc_compile = Command::new("zig")
        .args([
            "cc",
            "-std=c11",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            rt_dir.to_str().unwrap(),
        ])
        .arg(rt_dir.join("cbmc/harness_runtime.c"))
        .arg(rt_dir.join("prpl_owner.c"))
        .arg(rt_dir.join("prpl_tree.c"))
        .arg(rt_dir.join("prpl_mem.c"))
        .args(["-o", bin_cbmc.to_str().unwrap(), "-lm"])
        .output()
        .expect("compile cbmc harness");
    assert!(
        cbmc_compile.status.success(),
        "CBMC harness compile failed:\n{}",
        String::from_utf8_lossy(&cbmc_compile.stderr)
    );
    let cbmc_run = run_cmd_retry(&mut Command::new(&bin_cbmc));
    assert!(cbmc_run.status.success());
}

#[test]
fn libprpl_rt_passes_tsan_on_multi_worker_schedulers() {
    let rt_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/c11");
    let dir = tempdir().unwrap();
    let bin_tsan = dir.path().join("test_rt_tsan");
    let mut cmd = Command::new("zig");
    cmd.args([
        "cc",
        "-std=c11",
        "-O1",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-fsanitize=thread",
        "-D__SANITIZE_THREAD__",
        "-I",
        rt_dir.to_str().unwrap(),
    ]);
    cmd.arg(rt_dir.join("test_runtime.c"));
    for src in runtime_sources() {
        cmd.arg(src);
    }
    cmd.args(["-o", bin_tsan.to_str().unwrap(), "-lm", "-lpthread"]);
    let compile = cmd.output().expect("spawn zig cc tsan");
    assert!(
        compile.status.success(),
        "TSan compile failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = run_cmd_retry(&mut Command::new(&bin_tsan));
    assert!(
        run.status.success(),
        "TSan run failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
