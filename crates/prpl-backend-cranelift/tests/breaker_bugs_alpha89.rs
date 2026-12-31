//! Regression tests for v1.0.0-alpha.8.9 adversarial breaker bugs (#2, #3, #4) on Cranelift.

use prpl_backend_c11::rt_archive::{ensure_rt_archive, link_cranelift_object};
use prpl_backend_cranelift::{
    check_native_eligibility, compile_module_with_cranelift, compile_native_object,
};
use prpl_check::check_program;
use prpl_pir::{PirModule, lower_program};
use prpl_syntax::{ast::Program, parse};
use prpl_vm::{VmConfig, run_program};
use std::fs;
use std::process::Command;
use tempfile::tempdir;

fn parse_and_lower(src: &str, file: &str) -> (Program, PirModule) {
    let parsed = parse(src, file);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, file);
    assert!(
        checked.diags.iter().all(|d| !d.code.starts_with('E')),
        "check diags: {:?}",
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    (parsed.program, pir)
}

fn build_and_run_cranelift(pir: &PirModule) -> (bool, String, String) {
    let artifact = compile_native_object(pir).expect("cranelift native compile");
    let dir = tempdir().expect("tempdir");
    let obj_path = dir.path().join("user.o");
    let bin_path = dir.path().join("user_bin");
    fs::write(&obj_path, &artifact.object_bytes).expect("write .o");

    let rt_archive = ensure_rt_archive().expect("ensure libprpl_rt.a");
    link_cranelift_object(&obj_path, &rt_archive, &bin_path).expect("link");

    let exec = Command::new(&bin_path).output().expect("run native binary");
    (
        exec.status.success(),
        String::from_utf8_lossy(&exec.stdout).into_owned(),
        String::from_utf8_lossy(&exec.stderr).into_owned(),
    )
}

#[test]
fn bug2_module_level_let_mut_in_fn_fails_closed_instead_of_corrupting() {
    let mut_src = [
        "let mut x = 10",
        "fn add_to_x(v: int): int {",
        "    x += v",
        "    return x",
        "}",
        "let r = add_to_x(5)",
        "print(`{r}|{x}`)",
    ]
    .join("\n");
    let (_, pir) = parse_and_lower(&mut_src, "mut_global.prpl");
    let err = check_native_eligibility(&pir)
        .expect_err("Cranelift must fail closed on module-level let mut mutated in fn");
    assert!(err.contains("cranelift backend"), "unexpected error: {err}");
    assert!(
        compile_native_object(&pir).is_err(),
        "compile_native_object must fail closed on module-level let mut"
    );

    // Shadowing a module-level let mut with a local let inside fn remains valid.
    let shadow_src = [
        "let mut x = 10",
        "fn shadowed(v: int): int {",
        "    let mut x = 1",
        "    x += v",
        "    return x",
        "}",
        "let r = shadowed(5)",
        "print(`{r}|{x}`)",
    ]
    .join("\n");
    let (program, shadow_pir) = parse_and_lower(&shadow_src, "shadow_global.prpl");
    let (ok, out, err) = build_and_run_cranelift(&shadow_pir);
    assert!(ok, "shadowed local failed: {err}");
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(out, vm.stdout);
    assert_eq!(out, "6|10\n");
}

#[test]
fn bug3_float_modulo_matches_vm_and_traps_on_zero() {
    let src = [
        "let a = 5.5 % 2.0",
        "let b = -5.5 % 2.0",
        "print(`{a}|{b}`)",
    ]
    .join("\n");
    let (program, pir) = parse_and_lower(&src, "float_mod.prpl");
    let (ok, out, err) = build_and_run_cranelift(&pir);
    assert!(ok, "float mod failed: {err}");
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(out, vm.stdout);
    assert_eq!(out, "1.5|-1.5\n");

    let zero_src = "let a = 5.5 % 0.0\nprint(`{a}`)\n";
    let (_, zero_pir) = parse_and_lower(zero_src, "float_mod_zero.prpl");
    let (zero_ok, _, _) = build_and_run_cranelift(&zero_pir);
    assert!(!zero_ok, "5.5 % 0.0 must trap on Cranelift");
}

#[test]
fn bug4_int64_min_rem_neg1_returns_zero_matching_vm() {
    let src = [
        "fn rem_edge(a: int, b: int): int {",
        "    return a % b",
        "}",
        "let min_val = -9223372036854775807 - 1",
        "let r = rem_edge(min_val, -1)",
        "let r2 = rem_edge(-7, 3)",
        "print(`{r}|{r2}`)",
    ]
    .join("\n");
    let (program, pir) = parse_and_lower(&src, "int64_min_rem.prpl");
    let (ok, out, err) = build_and_run_cranelift(&pir);
    assert!(ok, "INT64_MIN % -1 must not trap: {err}");
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(out, vm.stdout);
    assert_eq!(out, "0|-1\n");

    // Also verify clif_compiler emits branch-to-zero rather than overflow trap for rem.
    let clif = compile_module_with_cranelift(&pir).expect("compile_module_with_cranelift");
    assert!(
        !clif.clif_ir.contains("int_ovf"),
        "rem_edge must not trap with int_ovf on INT64_MIN % -1:\n{}",
        clif.clif_ir
    );
}

#[test]
fn bug4_negative_list_indexing_matches_vm_and_faults_oob() {
    let src = [
        "let mut xs = [10, 20, 30]",
        "let last = xs[-1]",
        "let first = xs[-3]",
        "xs[-1] = 99",
        "xs[-2] += 5",
        "print(`{last}|{first}|{xs[-1]}|{xs[-2]}`)",
    ]
    .join("\n");
    let (program, pir) = parse_and_lower(&src, "neg_index.prpl");
    let (ok, out, err) = build_and_run_cranelift(&pir);
    assert!(ok, "negative list indexing failed: {err}");
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(out, vm.stdout);
    assert_eq!(out, "30|10|99|25\n");

    let oob_src = "let xs = [10, 20, 30]\nlet bad = xs[-4]\nprint(`{bad}`)\n";
    let (_, oob_pir) = parse_and_lower(oob_src, "neg_index_oob.prpl");
    let (oob_ok, _, oob_err) = build_and_run_cranelift(&oob_pir);
    assert!(!oob_ok, "xs[-4] must fault out-of-bounds");
    assert!(
        oob_err.contains("F003"),
        "expected F003 on xs[-4], got: {oob_err}"
    );
}
