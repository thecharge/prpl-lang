//! Integration tests for Task 5.5: Cranelift direct object linking against
//! precompiled `libprpl_rt.a` with zero C compiler subprocess on user code.

use prpl_backend_c11::rt_archive::ensure_rt_archive;
use prpl_backend_cranelift::compile_and_link_native;
use prpl_check::check_program;
use prpl_pir::{PirModule, lower_program};
use prpl_syntax::{ast::Program, parse};
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use tempfile::tempdir;

fn lower_source(src: &str, file: &str) -> (Program, PirModule) {
    let parsed = parse(src, file);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, file);
    let pir = lower_program(&parsed.program, &checked);
    (parsed.program, pir)
}

#[test]
fn direct_link_executes_arithmetic_loops_and_records_with_vm_parity() {
    let src = concat!(
        "type Pair = { a: int, b: int }\n",
        "fn weighted(p: Pair, k: int): int {\n",
        "    let mut total = p.a * k + p.b\n",
        "    for i in 1..=5 {\n",
        "        total += i * 2\n",
        "    }\n",
        "    return total\n",
        "}\n",
        "let p: Pair = { a: 7, b: 11 }\n",
        "print(`sum=` + text(weighted(p, 3)))\n",
    );
    let (program, pir) = lower_source(src, "direct_link_rec.prpl");
    let rt_archive = ensure_rt_archive().expect("ensure libprpl_rt.a");
    let dir = tempdir().expect("tempdir");
    let bin = dir.path().join("direct_rec_bin");

    let report = compile_and_link_native(&pir, &rt_archive, &bin).expect("direct link");
    assert!(report.object_bytes > 128);
    assert!(report.binary_bytes > 0);
    assert_eq!(report.compiled_functions, vec!["weighted"]);

    let exec = Command::new(&bin).output().expect("run binary");
    assert!(
        exec.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&exec.stderr)
    );
    let native_stdout = String::from_utf8_lossy(&exec.stdout);
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(exec.status.code().unwrap_or(-1), vm.exit_code);
    assert_eq!(native_stdout, vm.stdout);
    assert_eq!(native_stdout, "sum=62\n");
}

#[test]
fn direct_link_w5_edge_workload_matches_vm_and_builds_fast() {
    let src = include_str!("../../../lang-bench-360/workloads/w5_edge/prpl/baseline.prpl");
    let (program, pir) = lower_source(src, "w5_edge.prpl");
    let rt_archive = ensure_rt_archive().expect("ensure libprpl_rt.a");
    let dir = tempdir().expect("tempdir");
    let bin = dir.path().join("w5_direct_bin");

    let report = compile_and_link_native(&pir, &rt_archive, &bin).expect("direct link w5");
    assert!(report.binary_bytes > 0);
    assert!(
        report.compile_us < 2_000_000,
        "cranelift codegen took {} us",
        report.compile_us
    );

    let exec = Command::new(&bin).output().expect("run w5 binary");
    assert!(exec.status.success());
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(String::from_utf8_lossy(&exec.stdout), vm.stdout);
}

#[test]
fn direct_link_fails_closed_when_runtime_archive_is_missing() {
    let (_, pir) = lower_source("print(42)\n", "missing_rt.prpl");
    let dir = tempdir().expect("tempdir");
    let missing_rt = dir.path().join("nonexistent_libprpl_rt.a");
    let bin = dir.path().join("out_bin");

    let err = compile_and_link_native(&pir, &missing_rt, &bin).unwrap_err();
    assert!(
        err.contains("nonexistent_libprpl_rt.a"),
        "expected missing archive path in error: {err}"
    );
}
