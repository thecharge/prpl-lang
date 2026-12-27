//! Exercise signed zero, subnormal floats and JSON strings through the VM.
use prpl_vm::{Value, VmConfig, run_program};
#[test]
fn signed_zero_does_not_equal_the_least_subnormal() {
    assert_eq!(Value::Float(0.0), Value::Float(-0.0));
    assert_ne!(Value::Float(0.0), Value::Float(f64::from_bits(1)));
}
#[test]
fn whitespace_padded_json_strings_are_decoded() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("padded.json"), " \t\"alpha\" \n").unwrap();
    let parsed = prpl_syntax::parse(
        "let s = read(`padded.json`) as text or `failed`\nprint(s)\n",
        "validate.prpl",
    );
    assert!(parsed.diags.is_empty());
    let result = run_program(
        &parsed.program,
        &VmConfig {
            base_dir: dir.path().to_path_buf(),
            ..VmConfig::default()
        },
    );
    assert_eq!(result.exit_code, 0);
    assert_eq!(result.stdout.trim(), "alpha");
}
