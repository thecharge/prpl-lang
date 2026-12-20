//! Cross-backend E2E parity test for `std/bpe` across VM, C11, and LLVM.

use std::path::Path;
use std::process::Command;

fn prpl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_prpl")
}

#[test]
fn std_bpe_matches_across_vm_c11_and_llvm() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let tok_path = root.join("examples/bpe_tokenizer/tokenizer.json");
    let src = format!(
        r#"
use "std/bpe"
use "std/json"

fn main() {{
    let n = bpe.load("{}")
    let sample = `fn main() {{ print("Hello, PRPL! 🚀") }}`
    let ids = bpe.encode(sample)
    let back = bpe.decode(ids)
    let flat = bpe.encode_flat("alpha|beta", "|")
    print("{{n}}|{{len(ids)}}|{{back == sample}}|{{len(flat) > 2}}|{{json.format(ids[0..4])}}")
}}
"#,
        tok_path.display()
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("bpe_parity.prpl");
    std::fs::write(&file, src).expect("write");

    let run = |extra: &[&str]| -> String {
        let out = Command::new(prpl_bin())
            .arg("run")
            .args(extra)
            .arg(&file)
            .output()
            .expect("run");
        assert!(
            out.status.success(),
            "prpl run {extra:?} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };

    let vm = run(&["--vm"]);
    let c11 = run(&[]);
    let llvm = run(&["--backend", "llvm"]);
    assert!(
        vm.starts_with("2048|") && vm.contains("|true|true|"),
        "unexpected vm output: {vm}"
    );
    assert_eq!(vm, c11, "VM vs C11 std/bpe mismatch");
    assert_eq!(vm, llvm, "VM vs LLVM std/bpe mismatch");
}
