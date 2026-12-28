//! End-to-end differential VM, C11, LLVM, and SMT tests for the single-line
//! ternary operator (`cond ? then_expr : else_expr`) and power operator (`^`).

use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn run_prpl(source: &str, mode: &[&str]) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    std::fs::write(&file, source).expect("write prpl");
    let out = Command::new(prpl_bin())
        .args(["run", "--level", "2"])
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
fn ternary_and_power_match_across_vm_c11_llvm_and_smt() {
    let program = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/ternary_and_pow_e2e_ternary_and_power_match_across_vm_c11_llvm_and_s.prpl"
    ));

    let expected = "-1,0,1,42,19,512,8.0,big\n";
    let vm_out = run_prpl(program, &["--vm"]);
    assert_eq!(vm_out, expected, "VM output mismatch");

    let c11_out = run_prpl(program, &[]);
    assert_eq!(c11_out, expected, "C11 output mismatch");

    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    let llvm_bin = dir.path().join("ternary_pow_llvm");
    std::fs::write(&file, program).expect("write prpl");

    let build_llvm = Command::new(prpl_bin())
        .args(["build", "--level", "2", "--backend", "llvm"])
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

    let prove_out = Command::new(prpl_bin())
        .args(["prove", "--level", "2"])
        .arg(&file)
        .output()
        .expect("run prove");
    assert!(
        prove_out.status.success(),
        "SMT prove failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&prove_out.stdout),
        String::from_utf8_lossy(&prove_out.stderr),
    );
}

#[test]
fn ternary_rejects_non_bool_condition() {
    let bad = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/ternary_and_pow_e2e_ternary_rejects_non_bool_condition.prpl"
    ));
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("bad.prpl");
    std::fs::write(&file, bad).expect("write bad");
    let out = Command::new(prpl_bin())
        .arg("check")
        .arg(&file)
        .output()
        .expect("run check");
    assert!(
        !out.status.success(),
        "expected check failure for non-bool ternary condition"
    );
}
