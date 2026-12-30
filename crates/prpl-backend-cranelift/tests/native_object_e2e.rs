//! Unit and end-to-end native execution parity tests for the in-process Cranelift
//! direct-`.o` backend + precompiled `libprpl_rt.a` + fast linker (`Target 1, Path B`).

use prpl_backend_c11::rt_archive::{ensure_rt_archive, link_cranelift_object};
use prpl_backend_cranelift::{check_native_eligibility, compile_native_object};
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
    let pir = lower_program(&parsed.program, &checked);
    (parsed.program, pir)
}

fn build_and_run_cranelift(pir: &PirModule, args: &[&str]) -> (String, i32) {
    let artifact = compile_native_object(pir).expect("cranelift native compile");
    assert!(
        artifact.object_bytes.len() > 128,
        "expected non-trivial native object"
    );
    #[cfg(target_os = "linux")]
    assert_eq!(
        &artifact.object_bytes[..4],
        b"\x7fELF",
        "expected ELF relocatable object"
    );
    assert!(
        artifact.clif_ir.contains("function "),
        "expected verified CLIF IR"
    );

    let dir = tempdir().expect("tempdir");
    let obj_path = dir.path().join("user.o");
    let bin_path = dir.path().join("user_bin");
    fs::write(&obj_path, &artifact.object_bytes).expect("write .o");

    let rt_archive = ensure_rt_archive().expect("ensure libprpl_rt.a");
    let link_report = link_cranelift_object(&obj_path, &rt_archive, &bin_path).expect("link");
    assert!(link_report.binary_bytes > 0);

    let exec = Command::new(&bin_path)
        .args(args)
        .output()
        .expect("run native binary");
    let stdout = String::from_utf8_lossy(&exec.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&exec.stderr).into_owned();
    let code = exec.status.code().unwrap_or(-1);
    assert!(
        exec.status.success(),
        "native binary failed (code={code}): stderr={stderr}"
    );
    (stdout, code)
}

#[test]
fn unit_emits_verified_native_object_for_pure_arithmetic() {
    let (_, pir) = parse_and_lower(
        "fn add(a: int, b: int): int { return a + b }\nprint(add(20, 22))",
        "unit_add.prpl",
    );
    check_native_eligibility(&pir).expect("eligible");
    let art = compile_native_object(&pir).expect("compile");
    assert_eq!(art.compiled_functions, vec!["add"]);
    assert!(art.clif_ir.contains("sadd_overflow"));
    #[cfg(target_os = "linux")]
    assert_eq!(&art.object_bytes[..4], b"\x7fELF");
}

#[test]
fn unit_fails_closed_on_gpu_and_extern_constructs() {
    let gpu_src = include_str!("../../../examples/13_gpu_kernel.prpl");
    let (_, gpu_pir) = parse_and_lower(gpu_src, "13_gpu_kernel.prpl");
    let gpu_err = check_native_eligibility(&gpu_pir).unwrap_err();
    assert!(gpu_err.contains("@gpu"), "unexpected gpu error: {gpu_err}");

    let (_, ext_pir) = parse_and_lower("extern fn c_abs(x: int): int", "ext.prpl");
    let ext_err = check_native_eligibility(&ext_pir).unwrap_err();
    assert!(
        ext_err.contains("extern fn"),
        "unexpected extern error: {ext_err}"
    );
}

#[test]
fn e2e_hello_example_matches_vm_byte_for_byte() {
    let src = include_str!("../../../examples/01_hello.prpl");
    let (program, pir) = parse_and_lower(src, "01_hello.prpl");
    let (native_out, code) = build_and_run_cranelift(&pir, &[]);
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(code, vm.exit_code);
    assert_eq!(native_out, vm.stdout);
    assert_eq!(native_out, "Hello, PRPL!\n");
}

#[test]
fn e2e_arithmetic_loops_and_functions_match_vm() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-cranelift/jit_and_repl_cranelift_compiles_real_native_machine_code_and_.prpl"
    ));
    let (program, pir) = parse_and_lower(src, "arith_loops.prpl");
    let (native_out, code) = build_and_run_cranelift(&pir, &[]);
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(code, vm.exit_code);
    assert_eq!(native_out, vm.stdout);
    assert_eq!(native_out, "81 55 5050\n");
}

#[test]
fn e2e_w5_edge_benchmark_matches_vm_default_and_custom_arg() {
    let src = include_str!("../../../lang-bench-360/workloads/w5_edge/prpl/baseline.prpl");
    let (program, pir) = parse_and_lower(src, "w5_edge.prpl");

    let (native_default, code) = build_and_run_cranelift(&pir, &[]);
    let vm_default = run_program(&program, &VmConfig::default());
    assert_eq!(code, vm_default.exit_code);
    assert_eq!(native_default, vm_default.stdout);

    let (native_custom, code2) = build_and_run_cranelift(&pir, &["hello-cranelift"]);
    let vm_cfg = VmConfig {
        cli_args: vec!["hello-cranelift".to_owned()],
        ..VmConfig::default()
    };
    let vm_custom = run_program(&program, &vm_cfg);
    assert_eq!(code2, vm_custom.exit_code);
    assert_eq!(native_custom, vm_custom.stdout);
}

#[test]
fn e2e_floats_lists_and_records_match_vm() {
    let src = "type Point = { x: int, y: float }\nlet mut xs = [10, 20, 30]\nxs[1] = 25\nlet p: Point = { x: xs[1], y: 3.5 }\nprint(`{p.x} {p.y} {len(xs)}`)";
    let (program, pir) = parse_and_lower(src, "types.prpl");
    let (native_out, code) = build_and_run_cranelift(&pir, &[]);
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(code, vm.exit_code);
    assert_eq!(native_out, vm.stdout);
    assert_eq!(native_out, "25 3.5 3\n");
}

#[test]
fn e2e_while_skip_stop_and_float_math_match_vm() {
    let src = "let mut i = 0\nlet mut total = 0\nfor i < 10 {\ni += 1\nif i == 3 { skip }\nif i == 8 { stop }\ntotal += i\n}\nlet r = sqrt(16.0) + 1.5\nprint(`{total} {r}`)";
    let (program, pir) = parse_and_lower(src, "loops_math.prpl");
    let (native_out, code) = build_and_run_cranelift(&pir, &[]);
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(code, vm.exit_code);
    assert_eq!(native_out, vm.stdout);
    assert_eq!(native_out, "25 5.5\n");
}

#[test]
fn e2e_named_module_constants_match_vm() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-cranelift/named_consts_cranelift.prpl"
    ));
    let (program, pir) = parse_and_lower(src, "named_consts_cranelift.prpl");
    let (native_out, code) = build_and_run_cranelift(&pir, &[]);
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(code, vm.exit_code);
    assert_eq!(native_out, vm.stdout);
    assert_eq!(native_out, "65 4.5 ok 101\n");
}
