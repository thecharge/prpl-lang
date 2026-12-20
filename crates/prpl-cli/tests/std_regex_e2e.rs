//! End-to-end differential VM, C11, and LLVM tests for the 3-tier hybrid `std/regex`
//! engine: `is_match`, `is_match_i`, `find_all`, `replace`, `split`, and `ReDoS` immunity.

use std::process::Command;
use std::time::Instant;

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
fn hybrid_regex_operations_and_redos_immunity_match_across_vm_c11_and_llvm() {
    let program = r##"
use "std/regex"

fn main() {
    let m1 = regex.is_match("[a-z]+-[0-9]+", "order-42")
    let m2 = regex.is_match_i("prpl", "Hello PRPL!")
    let found = regex.find_all("[0-9]+", "a12b345c6")
    let replaced = regex.replace("[0-9]+", "a12b345c", "#")
    let parts = regex.split(",[ ]*", "red, green,  blue")
    let redos_hay = "a".repeat(20000)
    let redos_hit = regex.is_match("(a+)+b", redos_hay)
    print("{m1}|{m2}|{replaced}|{redos_hit}")
    print(found)
    print(parts)
}
"##;
    let expected = "\
true|true|a#b#c|false
[\"12\", \"345\", \"6\"]
[\"red\", \"green\", \"blue\"]
";
    let t0 = Instant::now();
    assert_eq!(run_prpl(program, &["--vm"]), expected, "VM output mismatch");
    assert!(
        t0.elapsed().as_secs() < 5,
        "VM ReDoS guard took too long: {:?}",
        t0.elapsed()
    );
    assert_eq!(run_prpl(program, &[]), expected, "C11 output mismatch");

    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    let llvm_bin = dir.path().join("rx_llvm");
    std::fs::write(&file, program).expect("write prpl");
    let build = Command::new(prpl_bin())
        .args(["build", "--backend", "llvm"])
        .arg(&file)
        .arg("-o")
        .arg(&llvm_bin)
        .output()
        .expect("llvm build");
    assert!(
        build.status.success(),
        "LLVM build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&llvm_bin).output().expect("run llvm");
    assert!(run.status.success());
    assert_eq!(String::from_utf8(run.stdout).expect("utf8"), expected);
}
