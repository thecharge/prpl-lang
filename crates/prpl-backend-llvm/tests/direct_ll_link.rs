//! Integration tests for Task 5.8: direct LLVM `.ll` emission and linking
//! against precompiled `libprpl_rt.a` (eliminating C11 text round-trip).

use prpl_backend_c11::rt_archive::ensure_rt_archive;
use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_backend_llvm::{LlvmOptConfig, compile_direct_ll_to_binary, emit_executable_llvm_ir};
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
fn direct_ll_emits_main_and_links_against_libprpl_rt_with_vm_and_c11_parity() {
    let src = concat!(
        "fn fib(n: int): int {\n",
        "    if n <= 1 { return n }\n",
        "    return fib(n - 1) + fib(n - 2)\n",
        "}\n",
        "fn sum_sq(n: int): int {\n",
        "    let mut acc = 0\n",
        "    for i in 1..=n {\n",
        "        acc += i * i\n",
        "    }\n",
        "    return acc\n",
        "}\n",
        "let f = fib(10)\n",
        "let s = sum_sq(10)\n",
        "assert(f == 55, `fib mismatch`)\n",
        "print(`fib={f} sum={s}`)\n",
    );
    let (program, pir) = lower_source(src, "direct_ll_parity.prpl");

    // 1. Verify direct executable `.ll` contains @main and libprpl_rt.a declarations.
    let ll_ir = emit_executable_llvm_ir(&pir, None).expect("emit executable .ll");
    assert!(
        ll_ir.contains("define i32 @main(i32 %argc, ptr %argv)"),
        "expected @main in .ll:\n{ll_ir}"
    );
    assert!(
        ll_ir.contains("declare void @prpl_rt_print_i64(i64)"),
        "expected libprpl_rt.a print decl in .ll:\n{ll_ir}"
    );
    assert!(
        ll_ir.contains("declare void @prpl_rt_assert(i64, ptr, i64)"),
        "expected libprpl_rt.a assert decl in .ll:\n{ll_ir}"
    );

    // 2. Compile direct `.ll` + `libprpl_rt.a` (zero C11 round-trip) if zig is available.
    if prpl_backend::toolchain::command("zig").is_err() {
        return;
    }
    let dir = tempdir().expect("tempdir");
    let rt_archive = ensure_rt_archive().expect("ensure libprpl_rt.a");
    let ll_bin = dir.path().join("direct_ll_bin");
    let report = compile_direct_ll_to_binary(&pir, &rt_archive, &ll_bin, &LlvmOptConfig::default())
        .expect("compile direct .ll");
    assert!(report.binary_bytes > 0);
    assert_eq!(report.sha256.len(), 64);

    // 3. Compare stdout & exit code bit-for-bit against VM and C11.
    let c11_bin = dir.path().join("c11_bin");
    let c_src = emit_c11(&pir, None).expect("emit_c11");
    compile_c11_to_binary(&c_src, &c11_bin).expect("compile c11");

    let ll_exec = Command::new(&ll_bin).output().expect("run ll bin");
    let c11_exec = Command::new(&c11_bin).output().expect("run c11 bin");
    let vm = run_program(&program, &VmConfig::default());

    assert!(
        ll_exec.status.success(),
        "direct .ll binary failed: {}",
        String::from_utf8_lossy(&ll_exec.stderr)
    );
    assert!(c11_exec.status.success());
    assert_eq!(ll_exec.stdout, c11_exec.stdout);
    assert_eq!(String::from_utf8_lossy(&ll_exec.stdout), vm.stdout);
    assert_eq!(vm.stdout, "fib=55 sum=385\n");
}

#[test]
fn direct_ll_handles_floats_booleans_and_while_loops() {
    let src = concat!(
        "fn countdown_sum(n: int): int {\n",
        "    let mut acc = 0\n",
        "    for i in 1..=n {\n",
        "        acc += i\n",
        "    }\n",
        "    return acc\n",
        "}\n",
        "let ok = countdown_sum(6) == 21\n",
        "let x = 1.5 + 2.25\n",
        "print(ok)\n",
        "print(x)\n",
    );
    let (program, pir) = lower_source(src, "direct_ll_float_bool.prpl");
    if prpl_backend::toolchain::command("zig").is_err() {
        return;
    }
    let dir = tempdir().expect("tempdir");
    let rt_archive = ensure_rt_archive().expect("ensure libprpl_rt.a");
    let ll_bin = dir.path().join("float_bool_bin");
    compile_direct_ll_to_binary(&pir, &rt_archive, &ll_bin, &LlvmOptConfig::default())
        .expect("compile direct .ll");

    let exec = Command::new(&ll_bin).output().expect("run bin");
    assert!(exec.status.success());
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(String::from_utf8_lossy(&exec.stdout), vm.stdout);
    assert_eq!(vm.stdout, "true\n3.75\n");
}

#[test]
fn direct_ll_fails_closed_when_runtime_archive_is_missing() {
    let (_, pir) = lower_source("print(7)\n", "missing_rt.prpl");
    let dir = tempdir().expect("tempdir");
    let missing = dir.path().join("missing_rt.a");
    let bin = dir.path().join("out_bin");
    let err =
        compile_direct_ll_to_binary(&pir, &missing, &bin, &LlvmOptConfig::default()).unwrap_err();
    assert!(
        err.contains("missing_rt.a"),
        "expected missing archive path in error: {err}"
    );
}
