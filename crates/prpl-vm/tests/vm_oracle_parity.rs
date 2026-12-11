//! Differential oracle parity tests comparing Rust `prpl-vm` against the
//! frozen P0 Python prototype VM on `examples/01_adults.prpl` .. `05_science.prpl`.

use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::fs;
use std::path::{Path, PathBuf};

fn proto_examples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../prototype/PRPL-Draft-6-E2E-v7/PRPL/examples")
}

fn run_example(file: &str, base_dir: &Path) -> prpl_vm::VmOutcome {
    let path = proto_examples_dir().join(file);
    let src = fs::read_to_string(&path).expect("read prototype example");
    let parsed = parse(&src, file);
    assert!(
        parsed.diags.is_empty(),
        "parse errors for {file}: {:?}",
        parsed.diags
    );
    run_program(
        &parsed.program,
        &VmConfig {
            base_dir: base_dir.to_path_buf(),
            max_steps: 2_000_000,
            ..VmConfig::default()
        },
    )
}

#[test]
fn parity_01_adults() {
    let dir = proto_examples_dir();
    let out = run_example("01_adults.prpl", &dir);
    assert_eq!(out.exit_code, 0);
    assert_eq!(
        out.stdout,
        "Ada from London is an adult\nChen from Taipei is an adult\n2 adults out of 4 people\n"
    );
}

#[test]
fn parity_02_errors() {
    let dir = proto_examples_dir();
    let out = run_example("02_errors.prpl", &dir);
    assert_eq!(out.exit_code, 0);
    assert_eq!(
        out.stdout,
        "hello Ada, age 36\nmissing file: data/missing.json\nbad data in data/bad.json\n"
    );
}

#[test]
fn parity_03_parallel() {
    let dir = proto_examples_dir();
    let out = run_example("03_parallel.prpl", &dir);
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, "[9, 10, 11, 12, 9, 10]\ntotal 61\n");
}

#[test]
fn parity_04_streams() {
    let dir = proto_examples_dir();
    let out = run_example("04_streams.prpl", &dir);
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, "[3, 13, 23, 43, 53]\n");
}

#[test]
fn parity_05_science_in_isolated_temp_dir() {
    let tmp = std::env::temp_dir().join(format!("prpl_vm_parity_05_{}", std::process::id()));
    fs::create_dir_all(&tmp).unwrap();
    let out = run_example("05_science.prpl", &tmp);
    let csv_written = fs::read_to_string(tmp.join("spring.csv")).unwrap_or_default();
    let _ = fs::remove_dir_all(&tmp);

    assert_eq!(out.exit_code, 0, "fault: {:?}", out.fault);
    assert_eq!(out.stdout, "wrote spring.csv\n0.3333333325000004\n");
    assert!(csv_written.lines().count() == 501);
}
