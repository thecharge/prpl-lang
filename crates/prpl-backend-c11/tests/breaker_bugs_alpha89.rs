//! Regression tests for v1.0.0-alpha.8.9 adversarial breaker bugs (#1 and #3) on C11.

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;

fn run_vm(src: &str, name: &str) -> (bool, String) {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let res = run_program(&parsed.program, &VmConfig::default());
    (
        res.fault.is_none() && res.exit_code == 0,
        res.stdout.trim().to_owned(),
    )
}

fn run_c11(src: &str, name: &str) -> (bool, String, String, String) {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(
        checked.diags.iter().all(|d| !d.code.starts_with('E')),
        "{name}: {:?}",
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    let c = emit_c11(&pir, None).expect("emit_c11");
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("bin");
    compile_c11_to_binary(&c, &bin).expect("compile_c11_to_binary");
    let out = Command::new(&bin).output().expect("run native");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        c,
    )
}

#[test]
fn bug1_module_level_let_mut_mutated_in_fn_matches_vm() {
    let src = [
        "let mut calls = 0",
        "fn side(ret: bool): bool {",
        "    calls += 1",
        "    return ret",
        "}",
        "let ok = side(false) && side(true)",
        "print(ok)",
        "print(calls)",
    ]
    .join("\n");
    let (vm_ok, vm_out) = run_vm(&src, "mut_global_direct.prpl");
    assert!(vm_ok, "VM failed");
    assert_eq!(vm_out, "false\n1");

    let (c_ok, c_out, c_err, _) = run_c11(&src, "mut_global_direct.prpl");
    assert!(c_ok, "C11 failed: {c_err}");
    assert_eq!(c_out, vm_out);
}

#[test]
fn bug1_module_level_let_mut_direct_set_in_fn_matches_vm() {
    let src = [
        "let mut flag = 0",
        "fn set_flag(): int {",
        "    flag = 42",
        "    return 1",
        "}",
        "let r = set_flag()",
        "print(r)",
        "print(flag)",
    ]
    .join("\n");
    let (vm_ok, vm_out) = run_vm(&src, "mut_global_set.prpl");
    assert!(vm_ok, "VM failed");
    assert_eq!(vm_out, "1\n42");

    let (c_ok, c_out, c_err, _) = run_c11(&src, "mut_global_set.prpl");
    assert!(c_ok, "C11 failed: {c_err}");
    assert_eq!(c_out, vm_out);
}

#[test]
fn bug3_float_modulo_uses_fmod_and_faults_f004_on_zero() {
    let src = [
        "fn fmod_val(a: float, b: float): float {",
        "    return a % b",
        "}",
        "let r = fmod_val(5.5, 2.0)",
        "let n = fmod_val(-5.5, 2.0)",
        "print(r == 1.5)",
        "print(n == -1.5)",
    ]
    .join("\n");
    let (vm_ok, vm_out) = run_vm(&src, "float_mod.prpl");
    assert!(vm_ok, "VM failed");
    assert_eq!(vm_out, "true\ntrue");

    let (c_ok, c_out, c_err, c_src) = run_c11(&src, "float_mod.prpl");
    assert!(c_ok, "C11 failed: {c_err}");
    assert_eq!(c_out, vm_out);
    assert!(
        c_src.contains("fmod("),
        "expected fmod() in emitted C11:\n{c_src}"
    );

    let div_zero = [
        "fn fmod_val(a: float, b: float): float {",
        "    return a % b",
        "}",
        "let r = fmod_val(5.5, 0.0)",
        "print(r == 0.0)",
    ]
    .join("\n");
    let (vm_zero_ok, _) = run_vm(&div_zero, "float_mod_zero.prpl");
    assert!(!vm_zero_ok, "VM must fault on 5.5 % 0.0");

    let (c_zero_ok, _, c_zero_err, _) = run_c11(&div_zero, "float_mod_zero.prpl");
    assert!(!c_zero_ok, "C11 must fault on 5.5 % 0.0");
    assert!(
        c_zero_err.contains("F004"),
        "expected F004 on float % 0.0, got: {c_zero_err}"
    );
}
