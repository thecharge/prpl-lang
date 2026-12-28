//! End-to-end differential VM, C11, and LLVM tests for:
//! - True streaming, schema-validated writers: `write_csv`, `write_psv`, `write_tsv`, `write_json`, `write_jsonl`
//! - Multi-type record spreads (`...TypeA, ...TypeB`), custom validation messages, and enum-keyed maps/records.

use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn run_in_dir(dir: &std::path::Path, source: &str, mode: &[&str]) -> String {
    let file = dir.join("main.prpl");
    std::fs::write(&file, source).expect("write prpl");
    let out = Command::new(prpl_bin())
        .args(["run", "--level", "2"])
        .args(mode)
        .arg(&file)
        .current_dir(dir)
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
fn streaming_writers_csv_psv_tsv_json_jsonl_match_across_vm_and_c11() {
    let program = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/streaming_writers_and_spreads_e2e_streaming_writers_csv_psv_tsv_json_jsonl_match_a.prpl"
    ));
    let vm_dir = tempfile::tempdir().expect("vm dir");
    let c11_dir = tempfile::tempdir().expect("c11 dir");
    assert_eq!(run_in_dir(vm_dir.path(), program, &["--vm"]), "true\n");
    assert_eq!(run_in_dir(c11_dir.path(), program, &[]), "true\n");

    for fname in ["out.csv", "out.psv", "out.tsv", "out.json", "out.jsonl"] {
        let vm_bytes = std::fs::read_to_string(vm_dir.path().join(fname)).expect(fname);
        let c11_bytes = std::fs::read_to_string(c11_dir.path().join(fname)).expect(fname);
        assert_eq!(vm_bytes, c11_bytes, "mismatch on {fname}");
    }
    assert!(!c11_dir.path().join("bad.csv").exists());
}

#[test]
fn multi_type_spreads_custom_validation_messages_and_enum_keyed_maps_match() {
    let program = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/streaming_writers_and_spreads_e2e_multi_type_spreads_custom_validation_messages_an.prpl"
    ));
    let dir = tempfile::tempdir().expect("dir");
    let vm_out = run_in_dir(dir.path(), program, &["--vm"]);
    let c11_out = run_in_dir(dir.path(), program, &[]);
    assert_eq!(vm_out, c11_out, "VM vs C11 mismatch");
    assert!(vm_out.starts_with("42|ada@prpl.dev|"));
    assert!(vm_out.contains("id must be between 1 and 9999"));
    assert!(vm_out.ends_with("|rw|r\n"));
}
