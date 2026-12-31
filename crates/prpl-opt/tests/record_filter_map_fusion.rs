//! Regression tests for `PRPL-11` / `SYS-FUSE-03`:
//! hygienic alpha-renaming, fail-closed fallback, and VM/C11 parity for typed
//! record `filter().map()` fusion with captures, fields, nested lambdas, and
//! cross-package pure helpers.

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::{Ty, check_program};
use prpl_opt::{
    EffectClass, ExternalCalleeFact, ExternalSummaries, OptEvidence, OptKind, OptReport, PcoLedger,
    lower_pure_stream_fusion, optimize_pir, optimize_pir_with_external,
};
use prpl_pir::{PirExpr, PirMemory, PirStmt, lower_program};
use prpl_syntax::ast::AssignOp;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::collections::BTreeMap;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn record_filter_map_fusion_hygienic_vm_and_c11_parity() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-opt/record_filter_map_fusion.prpl"
    ));
    let parsed = parse(src, "record_filter_map_fusion.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "record_filter_map_fusion.prpl");
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);

    let (opt_pir, report) = optimize_pir(&pir).expect("optimize_pir must succeed");
    assert!(
        report.streams_fused >= 3,
        "expected >=3 fused typed-record filter().map() chains, got {report:?}"
    );

    let mut opt_tree = opt_pir.clone();
    opt_tree.build_meta.memory = Some(PirMemory {
        packages: vec![("main".to_owned(), "tree".to_owned())],
        functions: BTreeMap::new(),
        budget: None,
    });
    let mut opt_slab = opt_pir;
    opt_slab.build_meta.memory = Some(PirMemory {
        packages: vec![("main".to_owned(), "slab".to_owned())],
        functions: BTreeMap::new(),
        budget: None,
    });
    let c_tree = emit_c11(&opt_tree, None).expect("emit_c11 (tree) must succeed");
    let c_slab = emit_c11(&opt_slab, None).expect("emit_c11 (slab) must succeed");
    for (engine, c_src) in [("tree", &c_tree), ("slab", &c_slab)] {
        assert!(
            !c_src.contains("prpl_v_r,") && !c_src.contains("prpl_v_r)"),
            "fused C11 ({engine}) must never leak undeclared binder `prpl_v_r`:\n{c_src}"
        );
    }

    let dir = tempdir().expect("tempdir");
    let unopt_bin = dir.path().join("record_fusion_unopt");
    let opt_tree_bin = dir.path().join("record_fusion_opt_tree");
    let opt_slab_bin = dir.path().join("record_fusion_opt_slab");
    compile_c11_to_binary(&emit_c11(&pir, None).expect("unopt c"), &unopt_bin)
        .expect("compile unopt C11");
    compile_c11_to_binary(&c_tree, &opt_tree_bin).expect("compile fused C11 (tree)");
    compile_c11_to_binary(&c_slab, &opt_slab_bin).expect("compile fused C11 (slab)");

    let vm = run_program(&parsed.program, &VmConfig::default());
    assert!(vm.fault.is_none(), "vm fault: {:?}", vm.fault);

    for (label, bin) in [
        ("unopt", &unopt_bin),
        ("opt-tree", &opt_tree_bin),
        ("opt-slab", &opt_slab_bin),
    ] {
        let out = Command::new(bin).output().expect("run binary");
        assert!(out.status.success(), "{label} failed: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            vm.stdout,
            "{label} output must match VM bit-for-bit"
        );
    }
    assert_eq!(vm.stdout, "[1, 4]\n[10, 40]\n[1, 2, 4]\n");
}

#[test]
fn record_filter_map_fusion_cross_package_external_purity() {
    let src = "fn main() { let x = 1 }\n";
    let parsed = parse(src, "ext_fusion.prpl");
    let checked = check_program(&parsed.program, "ext_fusion.prpl");
    let mut pir = lower_program(&parsed.program, &checked);

    let pred = PirExpr::Lambda {
        params: vec![("r".to_owned(), Ty::Unknown)],
        body: vec![PirStmt::Return(Some(PirExpr::Call {
            line: 1,
            callee: "pkg_pred".to_owned(),
            args: vec![PirExpr::FieldExpr {
                line: 1,
                base: Box::new(PirExpr::Var("r".to_owned(), Ty::Unknown)),
                field: "degree".to_owned(),
                ty: Ty::Int,
            }],
            ret_ty: Ty::Bool,
        }))],
        ret_ty: Ty::Bool,
    };
    let mapper = PirExpr::Lambda {
        params: vec![("r".to_owned(), Ty::Unknown)],
        body: vec![PirStmt::Return(Some(PirExpr::FieldExpr {
            line: 1,
            base: Box::new(PirExpr::Var("r".to_owned(), Ty::Unknown)),
            field: "id".to_owned(),
            ty: Ty::Int,
        }))],
        ret_ty: Ty::Int,
    };
    let chain = PirExpr::MethodCall {
        line: 1,
        receiver: Box::new(PirExpr::MethodCall {
            line: 1,
            receiver: Box::new(PirExpr::Var("rows".to_owned(), Ty::Unknown)),
            method: "filter".to_owned(),
            args: vec![pred],
            ret_ty: Ty::Unknown,
        }),
        method: "map".to_owned(),
        args: vec![mapper],
        ret_ty: Ty::Unknown,
    };
    pir.main_stmts.push(PirStmt::Expr(chain));

    // Without external summary, unknown cross-package callee must fail closed (unfused).
    let (_, report_unknown) = optimize_pir(&pir).expect("optimize without external");
    assert_eq!(report_unknown.streams_fused, 0);

    // With external pure summary from hypergraph, cross-package filter().map() fuses cleanly.
    let mut external = ExternalSummaries::new();
    external.insert(
        "pkg_pred".to_owned(),
        ExternalCalleeFact {
            effect: EffectClass::Pure,
            readonly_params: vec![true],
        },
    );
    let (opt_ext, report_ext) =
        optimize_pir_with_external(&pir, &external, None).expect("optimize with external");
    assert_eq!(report_ext.streams_fused, 1);
    assert!(matches!(
        opt_ext.main_stmts.last(),
        Some(PirStmt::Expr(PirExpr::ForExpr(..)))
    ));
}

#[test]
fn record_filter_map_fusion_fails_closed_on_hygiene_violation() {
    let src = "fn main() { let x = 1 }\n";
    let parsed = parse(src, "hygiene_fail.prpl");
    let checked = check_program(&parsed.program, "hygiene_fail.prpl");
    let mut pir = lower_program(&parsed.program, &checked);

    // Synthetic lambda whose nested ForExpr mutates the outer lambda binder `r`:
    // hygienic alpha-renaming must fail closed with `OptEvidence::Failed` and keep unfused.
    let bad_pred = PirExpr::Lambda {
        params: vec![("r".to_owned(), Ty::Unknown)],
        body: vec![PirStmt::Return(Some(PirExpr::ForExpr(
            Box::new(PirStmt::ForRange {
                var: "i".to_owned(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(1),
                inclusive: false,
                body: vec![PirStmt::Assign {
                    ty: Ty::Int,
                    line: 1,
                    name: "r".to_owned(),
                    op: AssignOp::Set,
                    value: PirExpr::Int(0),
                }],
            }),
            1,
        )))],
        ret_ty: Ty::Bool,
    };
    let mapper = PirExpr::Lambda {
        params: vec![("r".to_owned(), Ty::Unknown)],
        body: vec![PirStmt::Return(Some(PirExpr::Var("r".to_owned(), Ty::Int)))],
        ret_ty: Ty::Int,
    };
    let chain = PirExpr::MethodCall {
        line: 1,
        receiver: Box::new(PirExpr::MethodCall {
            line: 1,
            receiver: Box::new(PirExpr::Var("rows".to_owned(), Ty::Unknown)),
            method: "filter".to_owned(),
            args: vec![bad_pred],
            ret_ty: Ty::Unknown,
        }),
        method: "map".to_owned(),
        args: vec![mapper],
        ret_ty: Ty::Unknown,
    };
    pir.main_stmts.push(PirStmt::Expr(chain));

    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    lower_pure_stream_fusion(&mut pir, &mut ledger, &mut report);

    assert_eq!(report.streams_fused, 0, "must fail closed and stay unfused");
    assert!(matches!(
        pir.main_stmts.last(),
        Some(PirStmt::Expr(PirExpr::MethodCall { method, .. })) if method == "map"
    ));
    assert!(
        ledger.certificates.iter().any(|c| {
            c.kind == OptKind::PureStreamFusion && c.evidence == OptEvidence::Failed && !c.selected
        }),
        "expected Failed PCO certificate on hygiene violation: {:?}",
        ledger.certificates
    );
}
