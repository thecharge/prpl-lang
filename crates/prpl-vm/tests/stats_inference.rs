//! VM execution parity tests for `std/stats` inference helpers.
use prpl_check::check_program_with_soundness;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};

fn run_checked(src: &str) -> String {
    let parsed = parse(src, "stats_inference_vm.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program_with_soundness(&parsed.program, "stats_inference_vm.prpl");
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    let out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(
        out.exit_code, 0,
        "vm failed: stdout={} stderr={} fault={:?}",
        out.stdout, out.stderr, out.fault
    );
    out.stdout
}

#[test]
fn stats_centered_cos_i8_computes_exact_cosine_similarity() {
    let src = include_str!("../../../assets/prpl/crates/prpl-vm/stats_centered_cos_i8_exact.prpl");
    assert_eq!(run_checked(src), "true\n1.0\ntrue\ntrue\n");
}
