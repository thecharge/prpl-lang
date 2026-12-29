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

    // Structural PIR proof: `unique_reuse` is actually rewritten to in-place `AssignTarget`
    // loop, whereas `aliased_keep_copy` fails closed with zero `AssignTarget` rewrites.
    let unique_fn = opt_pir
        .functions
        .iter()
        .find(|f| f.name == "unique_reuse")
        .expect("unique_reuse fn");
    let aliased_fn = opt_pir
        .functions
        .iter()
        .find(|f| f.name == "aliased_keep_copy")
        .expect("aliased_keep_copy fn");
    assert!(
        contains_assign_target(&unique_fn.body),
        "expected real PIR in-place AssignTarget lowering in unique_reuse"
    );
    assert!(
        !contains_assign_target(&aliased_fn.body),
        "aliased buffer overwrite must not be rewritten in place"
    );

    let vm_out = run_vm(&prog).expect("vm run");
    let (ok, c11_out, stderr) = run_c11(&opt_pir);
    assert!(ok, "C11 failed: {stderr}");
    assert_eq!(vm_out, c11_out);
    assert_eq!(vm_out.trim(), "10\n109");
}

fn contains_assign_target(stmts: &[prpl_pir::PirStmt]) -> bool {
    stmts.iter().any(|s| match s {
        prpl_pir::PirStmt::AssignTarget { .. } => true,
        prpl_pir::PirStmt::If {
            then_body,
            else_body,
            ..
        } => contains_assign_target(then_body) || contains_assign_target(else_body),
        prpl_pir::PirStmt::ForRange { body, .. }
        | prpl_pir::PirStmt::ForEach { body, .. }
        | prpl_pir::PirStmt::While { body, .. }
        | prpl_pir::PirStmt::MemLimit { body, .. } => contains_assign_target(body),
        _ => false,
    })
}

#[test]
fn pco_storage_reuse_list_literal_and_mem_limit_native_proof() {
    let src = include_str!("../../../assets/prpl/opt/pco_storage_reuse_native.prpl");
    let (prog, pir) = lower_src(src, "pco_storage_reuse_native.prpl");
    let (opt_pir, report) = optimize_pir(&pir).expect("optimize");
    assert!(
        report.storage_reuses >= 3,
        "expected >= 3 lowered storage reuses, got {}",
        report.storage_reuses
    );
    let lit_fn = opt_pir
        .functions
        .iter()
        .find(|f| f.name == "reuse_list_lit")
        .expect("reuse_list_lit");
    assert!(contains_assign_target(&lit_fn.body));

    // Unoptimized VM and unoptimized C11 allocate 200 fresh 128-element lists,
    // exceeding the 64 KiB `mem.limit` and hitting `or -1`.
    let vm_out = run_vm(&prog).expect("vm run");
    assert_eq!(vm_out.trim(), "600\n-1");
    let (unopt_ok, unopt_c11_out, unopt_err) = run_c11(&pir);
    assert!(unopt_ok, "unoptimized C11 failed: {unopt_err}");
    assert_eq!(unopt_c11_out.trim(), "600\n-1");

    // With real PIR-level in-place StorageReuse, all 200 overwrites reuse the single
    // buffer in place, staying well within `mem.limit(64<KB>)` and computing 39800!
    let (ok, c11_out, stderr) = run_c11(&opt_pir);
    assert!(ok, "C11 tight-budget storage reuse failed: {stderr}");
    assert_eq!(c11_out.trim(), "600\n39800");
}

#[test]
fn hypergraph_cross_module_purity_flows_into_prpl_opt() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("prpl-hypergraph.sqlite");
    let mut store = prpl_query::SqliteHyperGraph::open(&db_path).expect("open hypergraph");
    let mut graph = prpl_query::HyperGraph::new();
    let lib_src = "@pure\nfn ext_mix(x: int): int {\n    return x * 3 + 1\n}\n";
    let _ = prpl_query::index_prpl_source(&mut graph, "lib/mix.prpl", lib_src);
    store.flush_graph(&graph).expect("flush hypergraph");

    let caller_src = include_str!("../../../assets/prpl/opt/pco_cross_module_purity_caller.prpl");
    let (_, pir) = lower_src(caller_src, "caller.prpl");

    // Without hypergraph summaries, external `ext_mix` fails closed to Impure.
    let (_, base_report) = optimize_pir(&pir).expect("optimize without hypergraph");
    assert_eq!(base_report.pure_calls_reused, 0);
    assert_eq!(base_report.invariants_hoisted, 0);

    // With hypergraph summaries from `prpl-hypergraph.sqlite`, `ext_mix` is proved Pure,
    // enabling cross-module CSE and LICM.
    let (opt_pir, hg_report) =
        prpl_opt::optimize_pir_with_hypergraph(&pir, &db_path).expect("optimize with hypergraph");
    assert!(
        hg_report.pure_calls_reused >= 1,
        "expected cross-module CSE from hypergraph, got {hg_report:?}"
    );
    assert!(
        hg_report.invariants_hoisted >= 1,
        "expected cross-module LICM from hypergraph, got {hg_report:?}"
    );
    let f = opt_pir
        .functions
        .iter()
        .find(|f| f.name == "use_ext")
        .expect("use_ext");
    assert!(
        f.markers.inferred_pure,
        "caller of hypergraph-proved pure extern should infer pure"
    );
}
