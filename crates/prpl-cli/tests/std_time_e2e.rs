//! End-to-end differential VM + native C11 tests for `std/time`:
//! valid parsing, boundaries, invalid inputs + `or` recovery, conversions, and clock domains.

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
    let llvm_bin = dir.path().join("time_llvm");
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
    assert!(
        emitted.contains("pv_std_time"),
        "missing pv_std_time in embedded C"
    );
}

#[test]
fn std_time_valid_boundaries_invalid_recovery_and_conversions_match_all_backends() {
    let program = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/std_time_e2e_std_time_valid_boundaries_invalid_recovery_and_c.prpl"
    ));
    let expected = "\
2026-12-20T07:30:00Z
true
2026-12-20T07:30:00.250Z
2026-12-20
2026-12-20 7:30:0
2027-01-01T00:00:00Z
2024-02-29
1969-12-31
true
true
-1,-2,-3,-4,-5
true
true
";
    assert_eq!(run_prpl(program, &["--vm"]), expected, "VM output mismatch");
    assert_eq!(run_prpl(program, &[]), expected, "C11 output mismatch");
    verify_llvm_and_embedded(program, expected);
}
