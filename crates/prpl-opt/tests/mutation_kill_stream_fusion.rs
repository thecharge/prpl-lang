//! Mutation-killing unit tests for `prpl_opt::stream_fusion`.

use prpl_opt::{ModuleFacts, OptReport, PcoLedger, lower_pure_stream_fusion_with_facts};
use prpl_pir::{
    CompilerMarkers, PirBuildMeta, PirExpr, PirFn, PirModule, PirOrAction, PirPrintPart, PirStmt,
    array::ArraySignature,
};
use prpl_syntax::ast::{AssignOp, BinOp};
use prpl_types::{Ty, WaitKind};
use std::collections::{BTreeMap, BTreeSet};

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

fn list_ty() -> Ty {
    Ty::List(Box::new(Ty::Int))
}

fn var_i(name: &str) -> PirExpr {
    PirExpr::Var(name.to_string(), Ty::Int)
}

fn var_l(name: &str) -> PirExpr {
    PirExpr::Var(name.to_string(), list_ty())
}

fn take_take(src: PirExpr, n1: i64, n2: i64) -> PirExpr {
    PirExpr::Call {
        callee: "take".to_string(),
        args: vec![
            PirExpr::Call {
                callee: "take".to_string(),
                args: vec![src, PirExpr::Int(n1)],
                ret_ty: list_ty(),
                line: 1,
            },
            PirExpr::Int(n2),
        ],
        ret_ty: list_ty(),
        line: 1,
    }
}

fn unary_lambda(param: &str, body_expr: PirExpr) -> PirExpr {
    PirExpr::Lambda {
        params: vec![(param.to_string(), Ty::Int)],
        ret_ty: Ty::Int,
        body: vec![PirStmt::Return(Some(body_expr))],
    }
}

fn call2(callee: &str, a: PirExpr, b: PirExpr) -> PirExpr {
    PirExpr::Call {
        callee: callee.to_string(),
        args: vec![a, b],
        ret_ty: list_ty(),
        line: 1,
    }
}

#[test]
fn fuse_streams_recursively_visits_all_stmt_and_expr_positions() {
    let tt = take_take(var_l("xs"), 5, 3);
    let mut pir = empty_module(
        vec![],
        vec![
            PirStmt::AssignTarget {
                target: tt.clone(),
                op: AssignOp::Set,
                value: tt.clone(),
                contract: None,
                guard: None,
                line: 1,
            },
            PirStmt::Assert {
                cond: tt.clone(),
                message: tt.clone(),
                line: 1,
            },
            PirStmt::Print(vec![PirPrintPart::Expr(tt.clone(), Ty::Int)]),
            PirStmt::ForEach {
                pat_names: vec!["x".to_string()],
                iter: tt.clone(),
                cap: None,
                body: vec![PirStmt::Expr(tt.clone())],
            },
            PirStmt::CapFor {
                var: "k".to_string(),
                start: tt.clone(),
                end: tt.clone(),
                inclusive: false,
                cap: 4,
                body: vec![PirStmt::Expr(tt.clone())],
            },
            PirStmt::Expr(PirExpr::OrElse {
                left: Box::new(tt.clone()),
                fallback: Box::new(tt.clone()),
                action: PirOrAction::Default,
                ty: list_ty(),
            }),
            PirStmt::Expr(PirExpr::Spread(Box::new(tt.clone()))),
            PirStmt::Expr(PirExpr::Ternary {
                cond: Box::new(tt.clone()),
                then_expr: Box::new(tt.clone()),
                else_expr: Box::new(tt.clone()),
                ty: list_ty(),
            }),
            PirStmt::Expr(PirExpr::List {
                elem_ty: list_ty(),
                items: vec![(false, tt.clone())],
            }),
            PirStmt::Expr(PirExpr::CheckRecord {
                expr: Box::new(tt.clone()),
                ranges: vec![],
                line: 1,
            }),
        ],
    );

    let facts = ModuleFacts::analyze(&pir);
    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    lower_pure_stream_fusion_with_facts(&mut pir, &facts, &mut ledger, &mut report);
    // 2 (AssignTarget) + 2 (Assert) + 1 (Print) + 2 (ForEach) + 3 (CapFor)
    // + 2 (OrElse) + 1 (Spread) + 3 (Ternary) + 1 (List) + 1 (CheckRecord) = 18
    assert_eq!(report.streams_fused, 18);
}

#[test]
fn take_take_boundary_zero_negative_impure_and_arity_guards() {
    let mut pir = empty_module(
        vec![],
        vec![
            // n1 == 0, n2 == 0 MUST fuse (kills `< 0` -> `<= 0`)
            PirStmt::Expr(take_take(var_l("xs"), 0, 0)),
            // Negative n1 or n2 MUST NOT fuse
            PirStmt::Expr(take_take(var_l("xs"), -1, 5)),
            PirStmt::Expr(take_take(var_l("xs"), 5, -1)),
            // Impure source MUST NOT fuse
            PirStmt::Expr(take_take(
                PirExpr::Call {
                    callee: "unknown_io".to_string(),
                    args: vec![],
                    ret_ty: list_ty(),
                    line: 1,
                },
                5,
                2,
            )),
            // Wrong arity on outer take MUST NOT fuse
            PirStmt::Expr(PirExpr::Call {
                callee: "take".to_string(),
                args: vec![var_l("xs")],
                ret_ty: list_ty(),
                line: 1,
            }),
            // Wrong inner callee MUST NOT fuse
            PirStmt::Expr(PirExpr::Call {
                callee: "take".to_string(),
                args: vec![
                    PirExpr::Call {
                        callee: "other".to_string(),
                        args: vec![var_l("xs"), PirExpr::Int(5)],
                        ret_ty: list_ty(),
                        line: 1,
                    },
                    PirExpr::Int(2),
                ],
                ret_ty: list_ty(),
                line: 1,
            }),
        ],
    );

    let facts = ModuleFacts::analyze(&pir);
    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    lower_pure_stream_fusion_with_facts(&mut pir, &facts, &mut ledger, &mut report);
    assert_eq!(report.streams_fused, 1);
}

#[test]
fn call_chain_and_method_chain_fusion_and_impurity_rejection() {
    let add1 = unary_lambda(
        "x",
        PirExpr::Binary {
            op: BinOp::Add,
            left: Box::new(var_i("x")),
            right: Box::new(PirExpr::Int(1)),
            ty: Ty::Int,
            line: 1,
        },
    );
    let mul2 = unary_lambda(
        "y",
        PirExpr::Binary {
            op: BinOp::Mul,
            left: Box::new(var_i("y")),
            right: Box::new(PirExpr::Int(2)),
            ty: Ty::Int,
            line: 1,
        },
    );
    let impure_lam = unary_lambda(
        "z",
        PirExpr::Call {
            callee: "unknown_io".to_string(),
            args: vec![var_i("z")],
            ret_ty: Ty::Int,
            line: 1,
        },
    );

    // Pure call-form map(map(xs, add1), mul2) -> fuses!
    let mut pir = empty_module(
        vec![],
        vec![
            PirStmt::Let {
                name: "_prpl_fuse_0".to_string(),
                ty: Ty::Int,
                value: PirExpr::Int(0),
                input: None,
                array: None,
            },
            PirStmt::Expr(call2(
                "map",
                call2("map", var_l("xs"), add1.clone()),
                mul2.clone(),
            )),
            PirStmt::Expr(call2(
                "map",
                call2("map", var_l("xs"), add1.clone()),
                impure_lam,
            )),
            PirStmt::Expr(call2(
                "other",
                call2("map", var_l("xs"), add1.clone()),
                mul2.clone(),
            )),
            PirStmt::Expr(call2(
                "map",
                call2("other", var_l("xs"), add1.clone()),
                mul2.clone(),
            )),
        ],
    );

    let facts = ModuleFacts::analyze(&pir);
    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    lower_pure_stream_fusion_with_facts(&mut pir, &facts, &mut ledger, &mut report);
    assert_eq!(report.streams_fused, 1);

    let rendered = format!("{:?}", pir.main_stmts[1]);
    assert!(!rendered.contains("\"_prpl_fuse_0\""), "{rendered}");
}

#[test]
fn method_chain_map_map_fuses() {
    let add1 = unary_lambda(
        "x",
        PirExpr::Binary {
            op: BinOp::Add,
            left: Box::new(var_i("x")),
            right: Box::new(PirExpr::Int(1)),
            ty: Ty::Int,
            line: 1,
        },
    );
    let mul2 = unary_lambda(
        "y",
        PirExpr::Binary {
            op: BinOp::Mul,
            left: Box::new(var_i("y")),
            right: Box::new(PirExpr::Int(2)),
            ty: Ty::Int,
            line: 1,
        },
    );
    let mut pir_m = empty_module(
        vec![],
        vec![PirStmt::Expr(PirExpr::MethodCall {
            receiver: Box::new(PirExpr::MethodCall {
                receiver: Box::new(var_l("xs")),
                method: "map".to_string(),
                args: vec![add1],
                ret_ty: list_ty(),
                line: 1,
            }),
            method: "map".to_string(),
            args: vec![mul2],
            ret_ty: list_ty(),
            line: 1,
        })],
    );
    let fm = ModuleFacts::analyze(&pir_m);
    let mut rm = OptReport::default();
    lower_pure_stream_fusion_with_facts(&mut pir_m, &fm, &mut PcoLedger::new(), &mut rm);
    assert_eq!(rm.streams_fused, 1);
}

#[test]
fn user_defined_take_disables_take_take_fusion() {
    let user_take = PirFn {
        name: "take".to_string(),
        params: vec![],
        param_defaults: vec![],
        param_setup_ends: vec![],
        has_rest_param: false,
        has_quantity_signature: false,
        arrays: ArraySignature::default(),
        mut_params: vec![],
        ret: Ty::Int,
        wait_kind: WaitKind::Sync,
        is_generator: false,
        is_isolated: false,
        is_gpu: false,
        is_checkpoint: false,
        stage_name: None,
        span_name: None,
        decorators: vec![],
        is_decorator: false,
        markers: CompilerMarkers::default(),
        body: vec![PirStmt::Return(Some(PirExpr::Int(0)))],
    };
    let mut pir2 = empty_module(
        vec![user_take],
        vec![PirStmt::Expr(take_take(var_l("xs"), 5, 2))],
    );
    let facts2 = ModuleFacts::analyze(&pir2);
    let mut r2 = OptReport::default();
    lower_pure_stream_fusion_with_facts(&mut pir2, &facts2, &mut PcoLedger::new(), &mut r2);
    assert_eq!(r2.streams_fused, 0);
}
