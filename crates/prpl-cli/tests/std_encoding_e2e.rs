//! Differential E2E test for `std/encoding` + quoted string keys in record literals
//! across VM, C11, LLVM, and freestanding Embedded targets.

use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

const SRC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/prpl/crates/prpl-cli/std_encoding_e2e_src.prpl"
));

#[test]
fn std_encoding_and_quoted_record_keys_vm_c11_llvm_embedded() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = dir.path().join("enc.prpl");
    std::fs::write(&src, SRC).expect("write src");

    let vm = Command::new(prpl_bin())
        .args(["run"])
        .arg(&src)
        .output()
        .expect("vm run");
    assert!(
        vm.status.success(),
        "vm: {}",
        String::from_utf8_lossy(&vm.stderr)
    );
    let vm_out = String::from_utf8_lossy(&vm.stdout).trim().to_owned();
    assert!(vm_out.contains("\"x-request-id\":\"01950000-0000-7000-8000-000000000001\""));

    for (name, backend) in [("c11", "c11"), ("llvm", "llvm")] {
        let bin = dir.path().join(format!("enc_{name}"));
        let build = Command::new(prpl_bin())
            .args(["build", "--backend", backend])
            .arg(&src)
            .arg("-o")
            .arg(&bin)
            .output()
            .expect("build");
        assert!(
            build.status.success(),
            "{name} build: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let run = Command::new(&bin).output().expect("run");
        assert!(run.status.success());
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), vm_out);
    }

    let emb = dir.path().join("enc_emb.c");
    let emb_build = Command::new(prpl_bin())
        .args(["build", "--embedded", "--emit-c"])
        .arg(&src)
        .arg("-o")
        .arg(&emb)
        .output()
        .expect("embedded build");
    assert!(
        emb_build.status.success(),
        "embedded: {}",
        String::from_utf8_lossy(&emb_build.stderr)
    );
}
