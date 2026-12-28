//! End-to-end tests for Proof-Carrying Optimization lowering (`Tasks 9.2–9.6`, `16.5`).

use prpl_backend_c11::compile_c11_to_binary;
use prpl_backend_c11::emit_val::emit_sync_val_module;
use prpl_opt::{OptEvidence, OptKind, certify_module, optimize_pir};
use prpl_pir::{PirModule, lower_program};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;

fn lower_src(src: &str, name: &str) -> (prpl_syntax::Program, PirModule) {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "parse errors: {:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, name);
    let check_errors: Vec<_> = checked
        .diags
        .iter()
        .filter(|d| d.code.starts_with('E'))
        .collect();
    assert!(check_errors.is_empty(), "check errors: {check_errors:?}");
    let pir = lower_program(&parsed.program, &checked);
    (parsed.program, pir)
}

fn run_vm(prog: &prpl_syntax::Program) -> Result<String, String> {
    let out = run_program(prog, &VmConfig::default());
    if let Some(err) = out.fault {
        return Err(err.message);
    }
    Ok(out.stdout)
}

fn run_c11(pir: &PirModule) -> (bool, String, String) {
    let c_src = emit_sync_val_module(pir, None).expect("emit C11");
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("prog");
    compile_c11_to_binary(&c_src, &bin).expect("compile C11");
    let out = Command::new(&bin).output().expect("run binary");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn pco_bounds_check_elision_lowers_immutable_and_guards_mutated() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-opt/pco_bounds_elision.prpl"
    ));
    let (prog, pir) = lower_src(src, "pco_bounds_elision.prpl");
    let ledger = certify_module(&pir);
    let bounds: Vec<_> = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::BoundsCheckElision)
        .collect();
    assert!(
        bounds.iter().any(|c| c.function == "sum_immutable"
            && c.evidence == OptEvidence::Proved
            && c.selected),
        "immutable 0..len(arr) must be Proved: {bounds:?}"
    );
    assert!(
        bounds.iter().any(|c| c.function == "sum_mutated"
            && c.evidence == OptEvidence::Unknown
            && !c.selected),
        "mutated arr must fail closed to Unknown: {bounds:?}"
    );

    let (opt_pir, _) = optimize_pir(&pir).expect("optimize");
    let c_src = emit_sync_val_module(&opt_pir, None).expect("emit C11");
    assert!(
        c_src.contains("prpl_ud_arr[prpl_uv_i]") || c_src.contains("pv_index_unchecked"),
        "expected bounds-check-elided fast path in C11 output"
    );

    let vm_out = run_vm(&prog).expect("vm run");
    let (ok, c11_out, stderr) = run_c11(&opt_pir);
    assert!(ok, "C11 failed: {stderr}");
    assert_eq!(vm_out, c11_out);
    assert_eq!(vm_out.trim(), "10\n91");
}

#[test]
fn pco_stream_fusion_fuses_pure_chains_and_preserves_impure_and_overflow() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-opt/pco_stream_fusion.prpl"
    ));
    let (prog, pir) = lower_src(src, "pco_stream_fusion.prpl");
    let (opt_pir, report) = optimize_pir(&pir).expect("optimize");
    assert!(
        report.streams_fused >= 3,
        "expected >= 3 fused pure stream chains, got {}",
        report.streams_fused
    );

    let vm_out = run_vm(&prog).expect("vm run");
    let (ok, c11_out, stderr) = run_c11(&opt_pir);
    assert!(ok, "C11 failed: {stderr}");
    assert_eq!(vm_out, c11_out);
    assert!(vm_out.contains("tap:10\ntap:20\n"));

    // Overflow negative test: fused `(x + 1)` followed by `(y - 1)` MUST still fault F002!
    let ov_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-opt/pco_stream_fusion_overflow.prpl"
    ));
    let (ov_prog, ov_pir) = lower_src(ov_src, "pco_stream_fusion_overflow.prpl");
    let (ov_opt, ov_report) = optimize_pir(&ov_pir).expect("optimize overflow");
    assert!(ov_report.streams_fused >= 1);
    assert!(run_vm(&ov_prog).is_err(), "VM must fault on i64::MAX + 1");
    let (ov_ok, _, ov_err) = run_c11(&ov_opt);
    assert!(!ov_ok, "C11 must fault F002 on fused overflow");
    assert!(
        ov_err.contains("F002"),
        "expected F002 overflow diagnostic, got: {ov_err}"
    );
}

#[test]
fn pco_storage_reuse_proves_unique_and_falls_back_on_alias() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-opt/pco_storage_reuse.prpl"
    ));
    let (prog, pir) = lower_src(src, "pco_storage_reuse.prpl");
    let ledger = certify_module(&pir);
    let reuses: Vec<_> = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::StorageReuse)
        .collect();
    assert!(
        reuses.iter().any(|c| c.function == "unique_reuse"
            && c.evidence == OptEvidence::Proved
            && c.selected),
        "unique buffer overwrite must be Proved: {reuses:?}"
    );
    assert!(
        reuses.iter().any(|c| c.function == "aliased_keep_copy"
            && c.evidence == OptEvidence::Unknown
            && !c.selected),
        "aliased buffer overwrite must fail closed to Unknown: {reuses:?}"
    );

    // JSON serialization round-trip invariant check.
    let json = ledger.to_json();
    assert!(json.contains("\"schema_version\": 1"));
    assert!(json.contains("\"kind\": \"StorageReuse\""));

    let (opt_pir, report) = optimize_pir(&pir).expect("optimize");
    assert!(report.storage_reuses >= 1);
    let vm_out = run_vm(&prog).expect("vm run");
    let (ok, c11_out, stderr) = run_c11(&opt_pir);
    assert!(ok, "C11 failed: {stderr}");
    assert_eq!(vm_out, c11_out);
    assert_eq!(vm_out.trim(), "10\n109");
}
