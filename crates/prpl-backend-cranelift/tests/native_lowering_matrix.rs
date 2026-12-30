//! Comprehensive native Cranelift `.o` lowering & execution matrix tests.
//! Covers floats, bools, text, format strings, lists, records, bitwise/math/text
//! methods, control flow (`if`, `for cond`, `for {}`, inclusive `for`, `skip`/`stop`,
//! `exit`, `assert`, ternary), trapping guards, and `TierUpJitEngine` `forever` loops.

use prpl_backend_c11::rt_archive::{ensure_rt_archive, link_cranelift_object};
use prpl_backend_cranelift::{
    TierUpJitEngine, compile_module_with_cranelift, compile_native_object,
};
use prpl_check::check_program;
use prpl_pir::{PirModule, lower_program};
use prpl_syntax::{ast::Program, parse};
use prpl_vm::{VmConfig, run_program};
use std::fs;
use std::process::{Command, Output};
use tempfile::tempdir;

fn parse_and_lower(src: &str, file: &str) -> (Program, PirModule) {
    let parsed = parse(src, file);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, file);
    let errs: Vec<_> = checked
        .diags
        .iter()
        .filter(|d| d.code.starts_with('E'))
        .collect();
    assert!(errs.is_empty(), "check errs: {errs:?}");
    let pir = lower_program(&parsed.program, &checked);
    (parsed.program, pir)
}

fn build_and_run_raw(pir: &PirModule, args: &[&str]) -> (Output, String) {
    let artifact = compile_native_object(pir).expect("cranelift compile");
    assert!(artifact.clif_ir.contains("function "));
    let dir = tempdir().expect("tempdir");
    let obj_path = dir.path().join("mod.o");
    let bin_path = dir.path().join("mod_bin");
    fs::write(&obj_path, &artifact.object_bytes).expect("write .o");
    let rt = ensure_rt_archive().expect("rt archive");
    link_cranelift_object(&obj_path, &rt, &bin_path).expect("link");
    let out = Command::new(&bin_path).args(args).output().expect("exec");
    (out, artifact.clif_ir)
}

fn assert_matches_vm(src: &str, file: &str, args: &[&str]) -> String {
    let (program, pir) = parse_and_lower(src, file);
    let (out, clif_ir) = build_and_run_raw(&pir, args);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let code = out.status.code().unwrap_or(-1);
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(
        code, vm.exit_code,
        "exit code mismatch; stdout={stdout:?} stderr={stderr}\nCLIF:\n{clif_ir}"
    );
    assert_eq!(stdout, vm.stdout, "stdout mismatch");
    stdout
}

#[test]
fn e2e_scalars_floats_bools_short_circuit_and_math_builtins() {
    let src = concat!(
        "use `std/math`\n",
        "fn bump(x: int): bool {\n",
        "    print(`BUMP`)\n",
        "    return x > 0\n",
        "}\n",
        "fn void_helper() {\n",
        "    let x = 1\n",
        "}\n",
        "fn main(): int {\n",
        "    void_helper()\n",
        "    let mut f: float = 2.5\n",
        "    f += 1.5\n",
        "    f -= 0.5\n",
        "    f *= 2.0\n",
        "    f /= 4.0\n",
        "    print(f, -f, 1.5 ^ 2.0)\n",
        "    print(1.0 == 1.0, 1.0 != 2.0, 1.0 < 2.0, 2.0 <= 2.0, 3.0 > 2.0, 2.0 >= 2.0)\n",
        "    print(1 == 1, 1 != 2, 1 < 2, 2 <= 2, 3 > 2, 2 >= 2, 2 ^ 5, 17 % 5)\n",
        "    print(!false, !true, ~0)\n",
        "    let a = false && bump(1)\n",
        "    let b = true || bump(1)\n",
        "    let c = true && (1 == 1)\n",
        "    let d = false || (2 == 2)\n",
        "    print(a, b, c, d)\n",
        "    let fa: float = abs(-3.5)\n",
        "    print(abs(-9), fa)\n",
        "    print(int(3.9), float(7) + 0.25, sqrt(2.25), math.sqrt(6.25), math.abs(-2.25))\n",
        "    print(math.floor(2.9) + 0.5, math.ceil(2.1) + 0.5, math.sin(0.0) + 0.5, math.cos(0.0) + 0.5)\n",
        "    let t = (3 > 2) ? 10 : 20\n",
        "    let tf = (3 < 2) ? 1.5 : 2.5\n",
        "    print(t, tf)\n",
        "    assert(t == 10, `t should be 10`)\n",
        "    return 0\n",
        "}\n",
    );
    let out = assert_matches_vm(src, "scalars.prpl", &[]);
    assert!(!out.contains("BUMP"), "short-circuit failed: {out}");
}

#[test]
fn e2e_text_format_and_lists() {
    let src = concat!(
        "use `std/text`\n",
        "fn main(): int {\n",
        "    let mut s = `hello`\n",
        "    let s2 = `hello`\n",
        "    s += ` world`\n",
        "    print(s, s == s2, s != s2, len(s))\n",
        "    let blen: int = text.byte_len(s)\n",
        "    let bat: int = text.byte_at(s, 0)\n",
        "    let bsl: text = text.slice(s, 0, 5)\n",
        "    print(blen, bat, bsl)\n",
        "    print(text(42), text(1.5), text(true), text(`ok`))\n",
        "    let fmt = `n={42} f={1.5} b={true} s={s2}`\n",
        "    print(fmt)\n",
        "    let mut nums = [10, 20, 30, 40]\n",
        "    nums[0] = 5\n",
        "    nums[1] += 3\n",
        "    nums[2] -= 4\n",
        "    nums[3] *= 2\n",
        "    print(len(nums), nums[0], nums[1], nums[2], nums[3])\n",
        "    let mut flts = [1.5, 2.5, 3.5]\n",
        "    flts[0] += 0.25\n",
        "    print(flts[0], flts[1], flts[2])\n",
        "    return 0\n",
        "}\n",
    );
    assert_matches_vm(src, "text_lists.prpl", &[]);
}

#[test]
fn e2e_records_and_bitwise_methods() {
    let src = concat!(
        "use `std/bits`\n",
        "type Point = {\n",
        "    x: int,\n",
        "    y: float,\n",
        "}\n",
        "fn make_pt(x: int, y: float): Point {\n",
        "    let p: Point = { x: x, y: y }\n",
        "    return p\n",
        "}\n",
        "fn main(): int {\n",
        "    let mut p: Point = make_pt(3, 4.5)\n",
        "    p.x += 7\n",
        "    p.y += 0.25\n",
        "    let fx: int = make_pt(9, 1.25).x\n",
        "    let fy: float = make_pt(9, 1.25).y\n",
        "    print(p.x, p.y, fx, fy)\n",
        "    print(6 & 3, 6 | 3, 1 << 4, 32 >> 2, 32 >>> 2)\n",
        "    let b1: int = bits.wrap_add(10, 5)\n",
        "    let b2: int = bits.wrap_sub(10, 5)\n",
        "    let b3: int = bits.wrap_mul(6, 7)\n",
        "    let b4: int = bits.and(6, 3)\n",
        "    let b5: int = bits.or(6, 3)\n",
        "    let b6: int = bits.xor(6, 3)\n",
        "    let b7: int = bits.not(0)\n",
        "    let b8: int = bits.shl(1, 3)\n",
        "    let b9: int = bits.shr(16, 2)\n",
        "    let b10: int = bits.rotl(1, 2)\n",
        "    let b11: int = bits.rotr(4, 2)\n",
        "    let b12: int = bits.popcount(7)\n",
        "    let b13: int = bits.clz(1)\n",
        "    let b14: int = bits.ctz(8)\n",
        "    print(b1, b2, b3, b4, b5, b6, b7, b8, b9, b10, b11, b12, b13, b14)\n",
        "    return 0\n",
        "}\n",
    );
    assert_matches_vm(src, "rec_bits.prpl", &[]);
}

#[test]
fn e2e_loops_control_flow_and_exits() {
    let src = concat!(
        "fn main(): int {\n",
        "    let mut s = 0\n",
        "    for i in 1..=5 {\n",
        "        if i == 2 { skip }\n",
        "        if i == 5 { stop }\n",
        "        s += i\n",
        "    }\n",
        "    let mut w = 0\n",
        "    for w < 4 {\n",
        "        w += 1\n",
        "    }\n",
        "    let mut fv = 0\n",
        "    for {\n",
        "        fv += 1\n",
        "        if fv == 3 { stop }\n",
        "    }\n",
        "    print(s, w, fv)\n",
        "    return 0\n",
        "}\n",
    );
    let out = assert_matches_vm(src, "loops.prpl", &[]);
    assert_eq!(out, "8 4 3\n");

    // Non-zero exit code via exit(7) and text exit(`fatal`).
    let (_, pir_code) = parse_and_lower("exit(7)\n", "exit_code.prpl");
    let (out_code, _) = build_and_run_raw(&pir_code, &[]);
    assert_eq!(out_code.status.code(), Some(7));

    let (_, pir_msg) = parse_and_lower("exit(`boom`)\n", "exit_msg.prpl");
    let (out_msg, _) = build_and_run_raw(&pir_msg, &[]);
    assert_eq!(out_msg.status.code(), Some(1));

    let (_, pir_void_main) = parse_and_lower("fn main() { print(99) }\n", "void_main.prpl");
    let (out_vm, _) = build_and_run_raw(&pir_void_main, &[]);
    assert!(out_vm.status.success());
    assert_eq!(String::from_utf8_lossy(&out_vm.stdout), "99\n");
}

#[test]
fn e2e_arithmetic_and_shift_guards_trap_safely() {
    let trap_cases = [
        ("rem_zero", "let x = 10\nlet y = 0\nprint(x % y)\n"),
        ("shift_oob", "let x = 1\nlet s = 64\nprint(x << s)\n"),
        ("assert_fail", "assert(false, `expected fail`)\n"),
    ];
    for (name, src) in trap_cases {
        let (_, pir) = parse_and_lower(src, &format!("{name}.prpl"));
        let (out, _) = build_and_run_raw(&pir, &[]);
        assert!(
            !out.status.success(),
            "expected non-zero/trap for {name}, got {:?}",
            out.status
        );
    }
}

#[test]
fn jit_engine_executes_forever_loop() {
    let (_, pir) = parse_and_lower(
        "fn spin(): int {\n  let mut i = 0\n  for {\n    i += 1\n    if i == 5 { return i }\n  }\n  return 0\n}\nprint(spin())\n",
        "jit_forever.prpl",
    );
    let compiled = compile_module_with_cranelift(&pir).expect("compile");
    assert!(compiled.compiled_functions.contains(&"spin".to_owned()));
    let mut jit = TierUpJitEngine::new(1);
    let res = jit.run_module(&pir).expect("exec");
    assert_eq!(res.stdout, "5\n");
}
