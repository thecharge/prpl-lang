use super::*;
use prpl_pir::{CompilerMarkers, PirBuildMeta, PirFn};
use prpl_syntax::ast::{AssignOp, BinOp};
use prpl_types::{Ty, WaitKind};
use std::collections::BTreeSet;

fn empty_module(functions: Vec<PirFn>, main_stmts: Vec<PirStmt>) -> PirModule {
    PirModule {
        records: BTreeMap::new(),
        record_field_c_types: BTreeMap::new(),
        record_field_arrays: BTreeMap::new(),
        type_checks: BTreeMap::new(),
        enums: BTreeMap::new(),
        packed_records: BTreeSet::new(),
        record_aligns: BTreeMap::new(),
        imports: Vec::new(),
        externs: Vec::new(),
        functions,
        main_stmts,
        tests: Vec::new(),
        proves: Vec::new(),
        build_meta: PirBuildMeta::default(),
    }
}

fn make_fn(name: &str, params: Vec<(String, Ty)>, body: Vec<PirStmt>) -> PirFn {
    let len = params.len();
    PirFn {
        name: name.to_owned(),
        params,
        param_defaults: vec![None; len],
        param_setup_ends: Vec::new(),
        has_rest_param: false,
        has_quantity_signature: false,
        arrays: prpl_pir::array::ArraySignature::default(),
        mut_params: vec![false; len],
        ret: Ty::Int,
        wait_kind: WaitKind::Sync,
        is_generator: false,
        is_isolated: false,
        is_gpu: false,
        is_checkpoint: false,
        stage_name: None,
        span_name: None,
        decorators: Vec::new(),
        is_decorator: false,
        markers: CompilerMarkers::default(),
        body,
    }
}

#[test]
fn select_if_proved_enforces_fail_closed_lattice() {
    let mut ledger = PcoLedger::new();
    assert!(ledger.select_if_proved(
        OptKind::RegionRewind,
        "f",
        "loop#0",
        OptEvidence::Proved,
        "proved arena rewind",
    ));
    for evidence in [
        OptEvidence::Bounded,
        OptEvidence::Tested,
        OptEvidence::Unknown,
        OptEvidence::Failed,
    ] {
        assert!(!ledger.select_if_proved(
            OptKind::BoundsCheckElision,
            "f",
            "index#1",
            evidence,
            "not proved",
        ));
    }
    assert_eq!(ledger.certificates.len(), 5);
    assert_eq!(ledger.selected_count(), 1);
    assert_eq!(ledger.fallback_count(), 4);
    assert!(ledger.certificates[0].selected);
    assert!(ledger.certificates[1..].iter().all(|c| !c.selected));
}

#[test]
fn certify_module_proves_safe_rewind_and_rejects_escaping_loop() {
    let safe_loop = PirStmt::ForRange {
        var: "i".to_owned(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(10),
        inclusive: false,
        body: vec![PirStmt::Let {
            input: None,
            array: None,
            name: "tmp".to_owned(),
            ty: Ty::Int,
            value: PirExpr::Var("i".to_owned(), Ty::Int),
        }],
    };
    let escaping_loop = PirStmt::ForRange {
        var: "j".to_owned(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(10),
        inclusive: false,
        body: vec![PirStmt::Expr(PirExpr::Lambda {
            params: Vec::new(),
            body: vec![PirStmt::Return(Some(PirExpr::Var("j".to_owned(), Ty::Int)))],
            ret_ty: Ty::Int,
        })],
    };
    let module = empty_module(
        vec![make_fn(
            "rewind_demo",
            Vec::new(),
            vec![safe_loop, escaping_loop],
        )],
        Vec::new(),
    );

    let ledger = certify_module(&module);
    let rewinds: Vec<_> = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::RegionRewind)
        .collect();
    assert_eq!(rewinds.len(), 2);
    assert_eq!(rewinds[0].evidence, OptEvidence::Proved);
    assert!(rewinds[0].selected);
    assert_eq!(rewinds[1].evidence, OptEvidence::Unknown);
    assert!(!rewinds[1].selected);
}

#[test]
fn certify_module_bounds_check_elision_proves_immutable_range_and_rejects_mutated() {
    let idx_expr = PirExpr::Index {
        line: 1,
        base: Box::new(PirExpr::Var("arr".to_owned(), Ty::List(Box::new(Ty::Int)))),
        index: Box::new(PirExpr::Var("i".to_owned(), Ty::Int)),
        ty: Ty::Int,
    };
    let safe_bounds = PirStmt::ForRange {
        var: "i".to_owned(),
        start: PirExpr::Int(0),
        end: PirExpr::ListLen("arr".to_owned()),
        inclusive: false,
        body: vec![PirStmt::Expr(idx_expr.clone())],
    };
    let mutated_bounds = PirStmt::ForRange {
        var: "i".to_owned(),
        start: PirExpr::Int(0),
        end: PirExpr::ListLen("arr".to_owned()),
        inclusive: false,
        body: vec![
            PirStmt::Assign {
                ty: Ty::List(Box::new(Ty::Int)),
                line: 2,
                name: "arr".to_owned(),
                op: AssignOp::Set,
                value: PirExpr::List {
                    items: Vec::new(),
                    elem_ty: Ty::Int,
                },
            },
            PirStmt::Expr(idx_expr),
        ],
    };
    let module = empty_module(
        vec![make_fn(
            "bounds_demo",
            vec![("arr".to_owned(), Ty::List(Box::new(Ty::Int)))],
            vec![safe_bounds, mutated_bounds],
        )],
        Vec::new(),
    );

    let ledger = certify_module(&module);
    let bounds: Vec<_> = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::BoundsCheckElision)
        .collect();
    assert_eq!(bounds.len(), 2);
    assert_eq!(bounds[0].evidence, OptEvidence::Proved);
    assert!(bounds[0].selected);
    assert_eq!(bounds[1].evidence, OptEvidence::Unknown);
    assert!(!bounds[1].selected);
}

#[test]
fn certify_module_stream_fusion_proves_pure_and_rejects_impure() {
    let pure_stage = PirExpr::Call {
        line: 1,
        callee: "map".to_owned(),
        args: vec![
            PirExpr::Var("xs".to_owned(), Ty::List(Box::new(Ty::Int))),
            PirExpr::Lambda {
                params: vec![("x".to_owned(), Ty::Int)],
                body: vec![PirStmt::Return(Some(PirExpr::Binary {
                    line: 1,
                    op: BinOp::Add,
                    left: Box::new(PirExpr::Var("x".to_owned(), Ty::Int)),
                    right: Box::new(PirExpr::Int(1)),
                    ty: Ty::Int,
                }))],
                ret_ty: Ty::Int,
            },
        ],
        ret_ty: Ty::List(Box::new(Ty::Int)),
    };
    let impure_stage = PirExpr::Call {
        line: 2,
        callee: "map".to_owned(),
        args: vec![
            PirExpr::Var("xs".to_owned(), Ty::List(Box::new(Ty::Int))),
            PirExpr::Lambda {
                params: vec![("x".to_owned(), Ty::Int)],
                body: vec![
                    PirStmt::Print(vec![PirPrintPart::Lit("side-effect".to_owned())]),
                    PirStmt::Return(Some(PirExpr::Var("x".to_owned(), Ty::Int))),
                ],
                ret_ty: Ty::Int,
            },
        ],
        ret_ty: Ty::List(Box::new(Ty::Int)),
    };
    let module = empty_module(
        Vec::new(),
        vec![PirStmt::Expr(pure_stage), PirStmt::Expr(impure_stage)],
    );

    let ledger = certify_module(&module);
    let streams: Vec<_> = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::PureStreamFusion)
        .collect();
    assert_eq!(streams.len(), 2);
    assert_eq!(streams[0].evidence, OptEvidence::Proved);
    assert!(streams[0].selected);
    assert_eq!(streams[0].function, "<main>");
    assert_eq!(streams[1].evidence, OptEvidence::Unknown);
    assert!(!streams[1].selected);
}
