//! End-to-end differential VM, C11, LLVM, and Embedded tests for first-class
//! `Decimal` literals (`19.99d`, `10d`), casting (`decimal(x)`, `x as decimal`),
//! and native arithmetic operators (`+`, `-`, `*`, `/`, `^`, unary `-`, comparisons)
//! with automatic widening from `int` and `float`.

use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn run_prpl(source: &str, mode: &[&str]) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    std::fs::write(&file, source).expect("write prpl");
    let out = Command::new(prpl_bin())
        .arg("run")
        .args(mode)
        .arg(&file)
        .output()
        .expect("run prpl");
    assert!(
        out.status.success(),
        "prpl run {:?} failed:\nstdout:\n{}\nstderr:\n{}",
        mode,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    String::from_utf8(out.stdout).expect("utf8 stdout")
}

#[test]
fn decimal_totals_survive_their_memory_limit() {
    let program = r"use `std/mem`
fn invoice(price: decimal): record {
    return mem.limit(4<MB>) {
        return { total: price + 0.50d }
    } or { total: 0d }
}
let first = invoice(100d)
let next = invoice(2d)
print(`{first.total},{next.total}`)";
    for mode in [
        &["--level", "2", "--vm"][..],
        &["--level", "2", "--mem-engine", "tree"],
        &["--level", "2", "--mem-engine", "slab"],
    ] {
        assert_eq!(run_prpl(program, mode), "100.50,2.50\n", "{mode:?}");
    }
}

#[test]
fn decimal_faults_distinguish_overflow_from_zero_and_recover() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("division.prpl");
    for mode in [&["--vm"][..], &[]] {
        for (expr, fault) in [
            (
                "1d / 0.0000000000000000000000001d",
                "F002: invalid decimal number",
            ),
            (
                "1000000000000000000000d / 2d",
                "F002: invalid decimal number",
            ),
            ("0d ^ -1", "F004: decimal division by zero"),
            ("1d / 0d", "F004: decimal division by zero"),
        ] {
            std::fs::write(&file, format!("let x = {expr}\nprint(`{{x}}`)\n")).unwrap();
            let out = Command::new(prpl_bin())
                .arg("run")
                .args(mode)
                .arg(&file)
                .output()
                .unwrap();
            let error = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{mode:?} {expr}: {error}");
            assert!(error.contains(fault), "{mode:?} {expr}: {error}");
            assert!(out.stdout.is_empty());
        }
        let valid = r"use `std/decimal`
let rounded = decimal.round(`12345678901234567890123456789012345678`, 2) or exit
let quotient = 10d / 4
print(`{rounded},{quotient}`)";
        assert_eq!(
            run_prpl(valid, mode),
            "12345678901234567890123456789012345678.00,2.5\n"
        );
    }
}

#[test]
fn native_decimal_literals_casts_and_math_match_across_vm_c11_llvm_and_embedded() {
    let program = r"
fn total_invoice(price: decimal, qty: int, tax: decimal): decimal {
    return (price * qty) * (1 + tax)
}

fn quad(a: decimal, b: decimal): decimal {
    return a + b^2
}

fn main() {
    let exact = 0.10d + 0.20d
    let eq_ok = exact == 0.3d
    let inv = total_invoice(19.99d, 3, 0.08d)
    let q = quad(1.5d, 2.5d)
    let neg_val = -inv
    let half = 10d / 4
    let cast_ok = decimal(`123.45`) + 10
    let validated = `99.95` as decimal or 0d
    let bad_recovered = `not-a-dec` as decimal or -1d
    let cmp_ok = 10d > 9 && 10d >= 10 && 10d < 10.5d
    let is_dec = exact is decimal
    print(`{exact},{eq_ok},{inv},{q},{neg_val},{half},{cast_ok},{validated},{bad_recovered},{cmp_ok},{is_dec}`)
    let small = 0d + 0.000001
    let precise = 1.2345678901234567 + 0d
    let big = decimal(1000000000000000.0)
    let neg = decimal(-0.000012345)
    let different = 0.000001 != 0.000002d
    let ordered = -0.000001d < 0.000001
    print(`{small},{precise},{big},{neg},{different},{ordered}`)
    let reciprocal = 2d ^ -2
    let ordinary = 1d / 4
    print(`{reciprocal},{ordinary}`)
}
";

    let expected = concat!(
        "0.30,true,64.7676,7.75,-64.7676,2.5,133.45,99.95,-1,true,true\n",
        "0.000001,1.2345678901234567,1000000000000000,-0.000012345,true,true\n",
        "0.250000000000000000,0.25\n",
    );
    let vm_out = run_prpl(program, &["--vm"]);
    assert_eq!(vm_out, expected, "VM output mismatch");

    let c11_out = run_prpl(program, &[]);
    assert_eq!(c11_out, expected, "C11 output mismatch");

    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    let llvm_bin = dir.path().join("dec_native_llvm");
    std::fs::write(&file, program).expect("write prpl");

    let build_llvm = Command::new(prpl_bin())
        .args(["build", "--backend", "llvm"])
        .arg(&file)
        .arg("-o")
        .arg(&llvm_bin)
        .output()
        .expect("build llvm");
    assert!(
        build_llvm.status.success(),
        "LLVM build failed:\n{}",
        String::from_utf8_lossy(&build_llvm.stderr)
    );
    let llvm_run = Command::new(&llvm_bin).output().expect("run llvm bin");
    assert!(llvm_run.status.success(), "LLVM binary failed");
    assert_eq!(
        String::from_utf8(llvm_run.stdout).expect("utf8"),
        expected,
        "LLVM output mismatch"
    );

    let build_emb = Command::new(prpl_bin())
        .args(["build", "--profile", "embedded", "--emit-c"])
        .arg(&file)
        .output()
        .expect("build embedded emit-c");
    assert!(
        build_emb.status.success(),
        "Embedded emit-c failed:\n{}",
        String::from_utf8_lossy(&build_emb.stderr)
    );
    let emitted = String::from_utf8(build_emb.stdout).expect("utf8 embedded c");
    assert!(emitted.contains("pv_dec("));
}
