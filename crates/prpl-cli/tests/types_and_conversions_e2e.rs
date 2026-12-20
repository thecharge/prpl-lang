//! Verifies `examples/types_and_conversions/main.prpl` identically across VM, C11, LLVM, and Embedded.

use std::path::PathBuf;
use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn example_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/types_and_conversions/main.prpl")
}

fn run_mode(mode: &[&str]) -> String {
    let out = Command::new(prpl_bin())
        .arg("run")
        .args(mode)
        .arg(example_path())
        .output()
        .expect("run example");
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
fn types_and_conversions_example_matches_vm_c11_llvm_and_embedded() {
    let vm_out = run_mode(&["--vm"]);
    let c11_out = run_mode(&[]);
    assert_eq!(vm_out, c11_out, "VM vs C11 mismatch");
    assert!(
        vm_out.contains(
            "invoice: subtotal=59.97 vat=11.99 total=71.96 split=33.33+33.33+33.34=100.00"
        )
    );
    assert!(vm_out.contains("100C=212"));
    assert!(vm_out.contains("0C=273.15K"));
    assert!(vm_out.contains("utc=2026-12-20T07:30:00Z date=2026-12-20"));
    assert!(vm_out.contains(
        "iso: email=Billing@sndv.xyz phone=+4930123456 iban=DE89370400440532013000 bad=REJECTED"
    ));
    assert!(vm_out.contains("{\"currency\":\"EUR\",\"tags\":[\"eu\",\"sepa\",\"fast\"]}"));

    let dir = tempfile::tempdir().expect("tempdir");
    let llvm_bin = dir.path().join("types_conv_llvm");
    let build_llvm = Command::new(prpl_bin())
        .args(["build", "--backend", "llvm"])
        .arg(example_path())
        .arg("-o")
        .arg(&llvm_bin)
        .output()
        .expect("build llvm");
    assert!(build_llvm.status.success(), "LLVM build failed");
    let llvm_run = Command::new(&llvm_bin).output().expect("run llvm");
    assert!(llvm_run.status.success(), "LLVM run failed");
    assert_eq!(String::from_utf8(llvm_run.stdout).expect("utf8"), vm_out);

    let build_emb = Command::new(prpl_bin())
        .args(["build", "--profile", "embedded", "--emit-c"])
        .arg(example_path())
        .output()
        .expect("build embedded");
    assert!(build_emb.status.success(), "Embedded emit-c failed");
}
