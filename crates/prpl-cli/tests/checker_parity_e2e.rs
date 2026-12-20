//! Regression tests verifying high-fidelity `expected` + `actual` return diagnostics,
//! mutable compound-assignment type/unit enforcement, and pre-bundle `prpl test` parity.

use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

#[test]
fn return_mismatch_reports_both_expected_and_actual_types() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("bad_ret.prpl");
    std::fs::write(
        &file,
        "fn get_count(): int {\n    return \"not-an-int\"\n}\n",
    )
    .expect("write");
    let out = Command::new(prpl_bin())
        .args(["check"])
        .arg(&file)
        .output()
        .expect("check");
    assert!(!out.status.success(), "expected E005 failure");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("return does not match int; got text"),
        "expected both expected and actual types in diagnostic, got:\n{stderr}"
    );
}

#[test]
fn compound_assign_and_test_command_enforce_soundness_and_capabilities() {
    let dir = tempfile::tempdir().expect("tempdir");
    let bad_assign = dir.path().join("bad_assign.prpl");
    std::fs::write(
        &bad_assign,
        "test \"bad_compound\" {\n    let mut n: int = 1\n    n += \"two\"\n    assert(n == 1)\n}\n",
    )
    .expect("write");
    for args in [&["check"][..], &["test"][..], &["test", "--vm"][..]] {
        let out = Command::new(prpl_bin())
            .args(args)
            .arg(&bad_assign)
            .output()
            .expect("run");
        assert!(
            !out.status.success(),
            "expected {:?} to reject `int += text`, stdout:\n{}\nstderr:\n{}",
            args,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
    }
}
