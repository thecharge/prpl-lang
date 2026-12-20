//! End-to-end differential VM, C11, LLVM, and Embedded tests for `std/decimal` and `std/iso`:
//! valid parsing, arithmetic, boundaries, invalid inputs + `or` recovery, and conversions.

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

fn verify_llvm_and_embedded(program: &str, expected: &str) {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    let llvm_bin = dir.path().join("dec_iso_llvm");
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
    assert!(emitted.contains("pv_std_decimal"));
    assert!(emitted.contains("pv_std_iso"));
}

#[test]
fn std_decimal_and_iso_match_across_vm_c11_llvm_and_embedded() {
    let program = r#"
use "std/decimal"
use "std/iso"

fn main() {
    let sum = decimal.add("0.10", "0.20") or exit
    let eq = decimal.cmp(sum, "0.3") or exit
    let sub = decimal.sub("10.00", "3.35") or exit
    let prod = decimal.mul("19.99", "3") or exit
    let quot = decimal.div("10", "3", 4) or exit
    let rnd = decimal.round("2.345", 2) or exit
    let from_i = decimal.from_int(42)
    let div0 = decimal.div("1", "0", 2) or "DIV0"
    let bad_d = decimal.parse("12.3.4") or "BAD_DEC"
    print("{sum}|{eq}|{sub}|{prod}|{quot}|{rnd}|{from_i}|{div0}|{bad_d}")

    let em = iso.email("Ops@SNDV.xyz") or exit
    let ph = iso.e164("+4930123456") or exit
    let cc = iso.country_code("bg") or exit
    let cur = iso.currency("eur") or exit
    let ib = iso.iban("DE89 3704 0044 0532 0130 00") or exit
    let id = iso.uuid("550E8400-E29B-41D4-A716-446655440000") or exit
    let u = iso.url("https://prpl.sndv.xyz/") or exit
    let ip4 = iso.ip_addr("127.0.0.1") or exit
    let sv = iso.semver("1.0.0-alpha.6") or exit
    print("{em}|{ph}|{cc}|{cur}|{ib}")
    print("{id}|{u}|{ip4}|{sv}")

    let b1 = iso.email("bad@@host") or "E_EM"
    let b2 = iso.e164("030123456") or "E_PH"
    let b3 = iso.iban("DE89370400440532013001") or "E_IB"
    let b4 = iso.uuid("not-a-uuid") or "E_ID"
    let b5 = iso.ip_addr("999.1.1.1") or "E_IP"
    let b6 = iso.semver("01.0.0") or "E_SV"
    print("{b1}|{b2}|{b3}|{b4}|{b5}|{b6}")
}
"#;
    let expected = "\
0.30|0|6.65|59.97|3.3333|2.35|42|DIV0|BAD_DEC
Ops@sndv.xyz|+4930123456|BG|EUR|DE89370400440532013000
550e8400-e29b-41d4-a716-446655440000|https://prpl.sndv.xyz/|127.0.0.1|1.0.0-alpha.6
E_EM|E_PH|E_IB|E_ID|E_IP|E_SV
";
    assert_eq!(run_prpl(program, &["--vm"]), expected, "VM output mismatch");
    assert_eq!(run_prpl(program, &[]), expected, "C11 output mismatch");
    verify_llvm_and_embedded(program, expected);
}
