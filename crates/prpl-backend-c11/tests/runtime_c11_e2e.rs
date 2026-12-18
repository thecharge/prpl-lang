//! Compiles and executes the pure-MIT C11 production runtime (`runtime/c11/`,
//! Tasks 8.1–8.10) under strict ISO C11 (`-Wall -Wextra -Werror`) with
//! ASan+UBSan and `TSan`, plus compiles the CBMC formal harness cleanly.

mod common;
use common::run_cmd_retry;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::tempdir;

fn runtime_sources(rt_dir: &Path) -> Vec<PathBuf> {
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

fn verify_sanitizer(mode: &str, rt_dir: &Path, binary: &Path) {
    let output = Command::new("bash")
        .arg(rt_dir.join("../../scripts/run_c11_sanitizer.sh"))
        .arg(mode)
        .arg(binary)
        .arg("-I")
        .arg(rt_dir)
        .arg(rt_dir.join("test_runtime.c"))
        .args(runtime_sources(rt_dir))
        .output()
        .expect("run native sanitizer gate");
    assert!(
        output.status.success(),
        "{mode}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("ALL PASS"));
}

#[test]
fn libprpl_rt_passes_strict_c11_asan_ubsan_and_cbmc_harness() {
    let rt_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/c11");
    let dir = tempdir().unwrap();
    verify_sanitizer(
        "address,undefined",
        &rt_dir,
        &dir.path().join("test_rt_asan"),
    );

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
    verify_sanitizer("thread", &rt_dir, &dir.path().join("test_rt_tsan"));
}
