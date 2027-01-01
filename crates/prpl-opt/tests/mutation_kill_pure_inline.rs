//! Mutation-killing unit tests for `prpl_opt::pure_inline` (`mod`, `hoist`, `contracts`).

use prpl_opt::{ModuleFacts, OptReport, optimize_pure_hot_wrappers};
use prpl_pir::{
    CompilerMarkers, PirBuildMeta, PirExpr, PirFn, PirModule, PirStmt, array::ArraySignature,
};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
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

fn hot_pure_fn(name: &str, params: Vec<(&str, Ty)>, body: Vec<PirStmt>) -> PirFn {
    let n = params.len();
    let markers = CompilerMarkers {
        is_pure: true,
        is_hot: true,
        ..Default::default()
    };
    PirFn {
        name: name.to_string(),
        params: params
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        param_defaults: vec![None; n],
        param_setup_ends: vec![0; n],
        has_rest_param: false,
        has_quantity_signature: false,
        arrays: ArraySignature::default(),
        mut_params: vec![false; n],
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
        markers,
        body,
    }
}

fn var_i(name: &str) -> PirExpr {
    PirExpr::Var(name.to_string(), Ty::Int)
}

fn call_i(callee: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::Call {
        callee: callee.to_string(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    }
}

fn assert_stmt(cond: PirExpr, msg: PirExpr) -> PirStmt {
    PirStmt::Assert {
        cond,
        message: msg,
        line: 1,
    }
}

fn body_with_lets(count: i32) -> Vec<PirStmt> {
    let mut stmts: Vec<PirStmt> = (0..count)
        .map(|k| PirStmt::Let {
            name: format!("t{k}"),
            ty: Ty::Int,
            value: PirExpr::Int(i64::from(k)),
            input: None,
            array: None,
        })
        .collect();
    stmts.push(PirStmt::Return(Some(var_i("a"))));
    stmts
}

#[test]
fn wrapper_eligibility_length_recursion_impurity_and_nested_inlining() {
    let ok8 = hot_pure_fn("ok8", vec![("a", Ty::Int)], body_with_lets(7));
    let bad9 = hot_pure_fn("bad9", vec![("a", Ty::Int)], body_with_lets(8));
    let f_recursive = hot_pure_fn(
        "f_recursive",
        vec![("a", Ty::Int)],
        vec![PirStmt::Return(Some(call_i(
            "f_recursive",
            vec![var_i("a")],
        )))],
    );
    let f_impure_msg = hot_pure_fn(
        "f_impure_msg",
        vec![("a", Ty::Int)],
        vec![
            assert_stmt(PirExpr::Bool(true), call_i("unknown_io", vec![])),
            PirStmt::Return(Some(var_i("a"))),
        ],
    );

    let main_stmts = vec![
        PirStmt::Expr(call_i("bad9", vec![PirExpr::Int(1)])),
        PirStmt::Expr(call_i("f_recursive", vec![PirExpr::Int(1)])),
        PirStmt::Expr(call_i("f_impure_msg", vec![PirExpr::Int(1)])),
        PirStmt::Expr(PirExpr::Unary {
            line: 1,
            op: UnaryOp::Neg,
            expr: Box::new(call_i("ok8", vec![PirExpr::Int(7)])),
        }),
        PirStmt::Expr(call_i("other", vec![call_i("ok8", vec![PirExpr::Int(9)])])),
        PirStmt::Expr(call_i("ok8", vec![])),
    ];
    let mut pir = empty_module(vec![ok8, bad9, f_recursive, f_impure_msg], main_stmts);
    let facts = ModuleFacts::analyze(&pir);
    let mut report = OptReport::default();
    optimize_pure_hot_wrappers(&mut pir, &facts, &mut report);
    assert_eq!(report.calls_inlined, 2);
}

#[test]
fn wrapper_eligibility_rejects_each_boundary_flag() {
    let ret_a = vec![PirStmt::Return(Some(var_i("a")))];
    let mut f_wait = hot_pure_fn("f_wait", vec![("a", Ty::Int)], ret_a.clone());
    f_wait.wait_kind = WaitKind::MayWait;
    let mut f_gen = hot_pure_fn("f_gen", vec![("a", Ty::Int)], ret_a.clone());
    f_gen.is_generator = true;
    let mut f_iso = hot_pure_fn("f_iso", vec![("a", Ty::Int)], ret_a.clone());
    f_iso.is_isolated = true;
    let mut f_gpu = hot_pure_fn("f_gpu", vec![("a", Ty::Int)], ret_a.clone());
    f_gpu.is_gpu = true;
    let mut f_chk = hot_pure_fn("f_chk", vec![("a", Ty::Int)], ret_a.clone());
    f_chk.is_checkpoint = true;
    let mut f_rest = hot_pure_fn("f_rest", vec![("a", Ty::Int)], ret_a.clone());
    f_rest.has_rest_param = true;
    let mut f_qty = hot_pure_fn("f_qty", vec![("a", Ty::Int)], ret_a.clone());
    f_qty.has_quantity_signature = true;
    let mut f_span = hot_pure_fn("f_span", vec![("a", Ty::Int)], ret_a.clone());
    f_span.span_name = Some("s".to_string());
    let mut f_stage = hot_pure_fn("f_stage", vec![("a", Ty::Int)], ret_a.clone());
    f_stage.stage_name = Some("s".to_string());
    let mut f_decor = hot_pure_fn("f_decor", vec![("a", Ty::Int)], ret_a.clone());
    f_decor.decorators = vec!["d".to_string()];
    let mut f_mut = hot_pure_fn("f_mut", vec![("a", Ty::Int), ("b", Ty::Int)], ret_a.clone());
    f_mut.mut_params = vec![false, true];
    let mut f_defaults = hot_pure_fn("f_defaults", vec![("a", Ty::Int), ("b", Ty::Int)], ret_a);
    f_defaults.param_defaults = vec![None, Some(PirExpr::Int(0))];

    let one_arg = [
        "f_wait", "f_gen", "f_iso", "f_gpu", "f_chk", "f_rest", "f_qty", "f_span", "f_stage",
        "f_decor",
    ];
    let mut main_stmts: Vec<PirStmt> = one_arg
        .iter()
        .map(|n| PirStmt::Expr(call_i(n, vec![PirExpr::Int(1)])))
        .collect();
    main_stmts.push(PirStmt::Expr(call_i(
        "f_mut",
        vec![PirExpr::Int(1), PirExpr::Int(2)],
    )));
    main_stmts.push(PirStmt::Expr(call_i(
        "f_defaults",
        vec![PirExpr::Int(1), PirExpr::Int(2)],
    )));

    let mut pir = empty_module(
        vec![
            f_wait, f_gen, f_iso, f_gpu, f_chk, f_rest, f_qty, f_span, f_stage, f_decor, f_mut,
            f_defaults,
        ],
        main_stmts,
    );
    let facts = ModuleFacts::analyze(&pir);
    let mut report = OptReport::default();
    optimize_pure_hot_wrappers(&mut pir, &facts, &mut report);
    assert_eq!(report.calls_inlined, 0);
}

#[test]
fn hoist_loop_preconditions_exclusive_inclusive_and_if_branches() {
    let inv = PirExpr::Binary {
        op: BinOp::Gt,
        left: Box::new(var_i("n")),
        right: Box::new(PirExpr::Int(0)),
        ty: Ty::Bool,
        line: 1,
    };
    let iv_cond = PirExpr::Binary {
        op: BinOp::Ge,
        left: Box::new(var_i("i")),
        right: Box::new(PirExpr::Int(0)),
        ty: Ty::Bool,
        line: 1,
    };
    let ok_msg = PirExpr::Text("ok".to_string());

    let mut pir = empty_module(
        vec![],
        vec![
            PirStmt::ForRange {
                var: "i".to_string(),
                start: PirExpr::Int(0),
                end: var_i("m"),
                inclusive: false,
                body: vec![
                    assert_stmt(inv.clone(), ok_msg.clone()),
                    assert_stmt(iv_cond, ok_msg.clone()),
                ],
            },
            PirStmt::ForRange {
                var: "j".to_string(),
                start: PirExpr::Int(0),
                end: var_i("m"),
                inclusive: true,
                body: vec![assert_stmt(inv.clone(), ok_msg.clone())],
            },
            PirStmt::If {
                cond: PirExpr::Bool(true),
                then_body: vec![PirStmt::ForRange {
                    var: "t".to_string(),
                    start: PirExpr::Int(0),
                    end: var_i("m"),
                    inclusive: false,
                    body: vec![assert_stmt(inv.clone(), ok_msg.clone())],
                }],
                else_body: vec![PirStmt::ForRange {
                    var: "e".to_string(),
                    start: PirExpr::Int(0),
                    end: var_i("m"),
                    inclusive: false,
                    body: vec![assert_stmt(inv, ok_msg)],
                }],
            },
        ],
    );

    let facts = ModuleFacts::analyze(&pir);
    let mut report = OptReport::default();
    optimize_pure_hot_wrappers(&mut pir, &facts, &mut report);
    assert_eq!(report.invariants_hoisted, 4);
    assert!(format!("{:?}", pir.main_stmts[0]).contains("op: Lt"));
    assert!(format!("{:?}", pir.main_stmts[2]).contains("op: Le"));
}

#[test]
fn hoist_loop_preconditions_blocks_mutation_impure_bounds_and_barriers() {
    let inv = PirExpr::Binary {
        op: BinOp::Gt,
        left: Box::new(var_i("n")),
        right: Box::new(PirExpr::Int(0)),
        ty: Ty::Bool,
        line: 1,
    };
    let ok_msg = PirExpr::Text("ok".to_string());

    let mut pir = empty_module(
        vec![],
        vec![
            PirStmt::ForRange {
                var: "k".to_string(),
                start: PirExpr::Int(0),
                end: var_i("m"),
                inclusive: false,
                body: vec![
                    assert_stmt(inv.clone(), ok_msg.clone()),
                    PirStmt::Assign {
                        name: "n".to_string(),
                        ty: Ty::Int,
                        op: AssignOp::Set,
                        value: PirExpr::Int(5),
                        line: 1,
                    },
                ],
            },
            PirStmt::ForRange {
                var: "p".to_string(),
                start: call_i("unknown_io", vec![]),
                end: var_i("m"),
                inclusive: false,
                body: vec![assert_stmt(inv.clone(), ok_msg.clone())],
            },
            PirStmt::ForRange {
                var: "q".to_string(),
                start: PirExpr::Int(0),
                end: var_i("m"),
                inclusive: false,
                body: vec![
                    PirStmt::Expr(call_i("unknown_io", vec![])),
                    assert_stmt(inv, ok_msg),
                ],
            },
        ],
    );

    let facts = ModuleFacts::analyze(&pir);
    let mut report = OptReport::default();
    optimize_pure_hot_wrappers(&mut pir, &facts, &mut report);
    assert_eq!(report.invariants_hoisted, 0);
}
