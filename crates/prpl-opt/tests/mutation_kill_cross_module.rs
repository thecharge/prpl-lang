//! Mutation-killing unit tests for `prpl_opt::cross_module`.

use prpl_opt::{
    CrossModuleCatalog, CrossModuleFnFact, EffectClass, IntRange, OptReport,
    optimize_pir_with_cross_module, run_cross_module_pass,
};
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

fn simple_fn(name: &str, params: Vec<(&str, Ty)>, body: Vec<PirStmt>) -> PirFn {
    let n = params.len();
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
        markers: CompilerMarkers::default(),
        body,
    }
}

fn var_i(name: &str) -> PirExpr {
    PirExpr::Var(name.to_string(), Ty::Int)
}

fn bin_i(op: BinOp, left: PirExpr, right: PirExpr) -> PirExpr {
    PirExpr::Binary {
        op,
        left: Box::new(left),
        right: Box::new(right),
        ty: Ty::Int,
        line: 1,
    }
}

fn call_i(callee: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::Call {
        callee: callee.to_string(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    }
}

#[test]
fn register_pir_module_noalias_and_inline_eligibility_flags() {
    let mut f_zero = simple_fn("zero", vec![], vec![PirStmt::Return(Some(PirExpr::Int(7)))]);
    f_zero.markers.is_noalias = false;

    let f_four = simple_fn(
        "four",
        vec![
            ("a", Ty::Int),
            ("b", Ty::Int),
            ("c", Ty::Int),
            ("d", Ty::Int),
        ],
        vec![PirStmt::Return(Some(bin_i(
            BinOp::Add,
            var_i("a"),
            var_i("d"),
        )))],
    );
    let f_five = simple_fn(
        "five",
        vec![
            ("a", Ty::Int),
            ("b", Ty::Int),
            ("c", Ty::Int),
            ("d", Ty::Int),
            ("e", Ty::Int),
        ],
        vec![PirStmt::Return(Some(var_i("a")))],
    );
    let ext = empty_module(vec![f_zero, f_four, f_five], vec![]);
    let mut cat = CrossModuleCatalog::new();
    cat.register_pir_module(&ext);

    assert!(!cat.callees["zero"].noalias_params);
    assert!(cat.callees["four"].noalias_params);
    assert!(cat.callees["four"].inline_body.is_some());
    assert!(cat.callees["five"].inline_body.is_none());
}

#[test]
fn register_pir_module_rejects_each_ineligible_flag() {
    let ret_a = vec![PirStmt::Return(Some(var_i("a")))];
    let mut f_wait = simple_fn("f_wait", vec![("a", Ty::Int)], ret_a.clone());
    f_wait.wait_kind = WaitKind::MayWait;
    let mut f_gen = simple_fn("f_gen", vec![("a", Ty::Int)], ret_a.clone());
    f_gen.is_generator = true;
    let mut f_iso = simple_fn("f_iso", vec![("a", Ty::Int)], ret_a.clone());
    f_iso.is_isolated = true;
    let mut f_gpu = simple_fn("f_gpu", vec![("a", Ty::Int)], ret_a.clone());
    f_gpu.is_gpu = true;
    let mut f_chk = simple_fn("f_chk", vec![("a", Ty::Int)], ret_a.clone());
    f_chk.is_checkpoint = true;
    let mut f_rest = simple_fn("f_rest", vec![("a", Ty::Int)], ret_a.clone());
    f_rest.has_rest_param = true;
    let mut f_span = simple_fn("f_span", vec![("a", Ty::Int)], ret_a.clone());
    f_span.span_name = Some("sp".to_string());
    let mut f_stage = simple_fn("f_stage", vec![("a", Ty::Int)], ret_a.clone());
    f_stage.stage_name = Some("st".to_string());
    let mut f_mut = simple_fn("f_mut", vec![("a", Ty::Int), ("b", Ty::Int)], ret_a);
    f_mut.mut_params = vec![false, true];

    let ext = empty_module(
        vec![
            f_wait, f_gen, f_iso, f_gpu, f_chk, f_rest, f_span, f_stage, f_mut,
        ],
        vec![],
    );
    let mut cat = CrossModuleCatalog::new();
    cat.register_pir_module(&ext);

    assert!(!cat.callees["f_mut"].noalias_params);
    for rejected in [
        "f_wait", "f_gen", "f_iso", "f_gpu", "f_chk", "f_rest", "f_span", "f_stage", "f_mut",
    ] {
        assert!(
            cat.callees[rejected].inline_body.is_none(),
            "{rejected} must not be inline-eligible"
        );
    }
}

#[test]
fn pure_scalar_expr_validation_rejects_non_params_and_non_scalars() {
    let f_bad_var = simple_fn(
        "bad_var",
        vec![("a", Ty::Int)],
        vec![PirStmt::Return(Some(var_i("other")))],
    );
    let f_bad_left = simple_fn(
        "bad_left",
        vec![("a", Ty::Int)],
        vec![PirStmt::Return(Some(bin_i(
            BinOp::Add,
            var_i("other"),
            var_i("a"),
        )))],
    );
    let f_bad_right = simple_fn(
        "bad_right",
        vec![("a", Ty::Int)],
        vec![PirStmt::Return(Some(bin_i(
            BinOp::Add,
            var_i("a"),
            var_i("other"),
        )))],
    );
    let f_bad_text = simple_fn(
        "bad_text",
        vec![("a", Ty::Int)],
        vec![PirStmt::Return(Some(PirExpr::Text("nope".to_string())))],
    );
    let f_impure = simple_fn(
        "impure_ret",
        vec![("a", Ty::Int)],
        vec![PirStmt::Return(Some(call_i(
            "unknown_io",
            vec![var_i("a")],
        )))],
    );

    let ext = empty_module(
        vec![f_bad_var, f_bad_left, f_bad_right, f_bad_text, f_impure],
        vec![],
    );
    let mut cat = CrossModuleCatalog::new();
    cat.register_pir_module(&ext);

    for name in ["bad_var", "bad_left", "bad_right", "bad_text", "impure_ret"] {
        assert!(
            cat.callees[name].inline_body.is_none(),
            "{name} must not have inline_body"
        );
    }
}

#[test]
fn catalog_lookup_guards_and_partial_ranges() {
    let mut cat = CrossModuleCatalog::new();
    assert!(cat.inline_candidate("missing").is_none());
    assert!(cat.callee_return_range("missing").is_none());

    cat.insert(CrossModuleFnFact {
        name: "arity_mismatch".to_string(),
        effect: EffectClass::Pure,
        readonly_params: vec![true],
        noalias_params: true,
        return_range: Some(IntRange {
            min: None,
            max: Some(10),
        }),
        inline_body: Some((vec!["a".to_string(), "b".to_string()], var_i("a"))),
    });
    assert!(cat.inline_candidate("arity_mismatch").is_none());
    assert!(cat.callee_return_range("arity_mismatch").is_none());

    cat.insert(CrossModuleFnFact {
        name: "mixed_ro".to_string(),
        effect: EffectClass::Pure,
        readonly_params: vec![true, false],
        noalias_params: false,
        return_range: Some(IntRange {
            min: Some(0),
            max: None,
        }),
        inline_body: Some((vec!["a".to_string(), "b".to_string()], var_i("a"))),
    });
    assert!(cat.inline_candidate("mixed_ro").is_none());
    assert!(cat.callee_return_range("mixed_ro").is_none());

    cat.insert(CrossModuleFnFact {
        name: "impure_ranged".to_string(),
        effect: EffectClass::Impure,
        readonly_params: vec![],
        noalias_params: false,
        return_range: Some(IntRange {
            min: Some(0),
            max: Some(10),
        }),
        inline_body: None,
    });
    assert!(cat.callee_return_range("impure_ranged").is_none());
}

#[test]
fn inline_cross_expr_recursion_and_call_guards() {
    let mut cat = CrossModuleCatalog::new();
    cat.insert(CrossModuleFnFact {
        name: "inc".to_string(),
        effect: EffectClass::Pure,
        readonly_params: vec![true],
        noalias_params: true,
        return_range: None,
        inline_body: Some((
            vec!["x".to_string()],
            bin_i(BinOp::Add, var_i("x"), PirExpr::Int(1)),
        )),
    });
    cat.insert(CrossModuleFnFact {
        name: "pair".to_string(),
        effect: EffectClass::Pure,
        readonly_params: vec![true, true],
        noalias_params: true,
        return_range: None,
        inline_body: Some((
            vec!["x".to_string(), "y".to_string()],
            bin_i(BinOp::Add, var_i("x"), var_i("y")),
        )),
    });

    let mut module = empty_module(
        vec![],
        vec![
            // Unary recursion
            PirStmt::Expr(PirExpr::Unary {
                line: 1,
                op: UnaryOp::Neg,
                expr: Box::new(call_i("inc", vec![PirExpr::Int(2)])),
            }),
            // Binary left & right recursion
            PirStmt::Expr(bin_i(
                BinOp::Add,
                call_i("inc", vec![PirExpr::Int(3)]),
                call_i("inc", vec![PirExpr::Int(4)]),
            )),
            // Nested call arg recursion + unknown outer callee (must not count as rejected_impure)
            PirStmt::Expr(call_i(
                "not_in_catalog",
                vec![call_i("inc", vec![PirExpr::Int(5)])],
            )),
            // Arity mismatch on known pure callee -> must NOT inline
            PirStmt::Expr(call_i("pair", vec![PirExpr::Int(1)])),
            // Partially non-evaluated args `[Int(1), Binary(...)]` -> must NOT inline
            PirStmt::Expr(call_i(
                "pair",
                vec![
                    PirExpr::Int(1),
                    bin_i(BinOp::Add, PirExpr::Int(2), PirExpr::Int(3)),
                ],
            )),
        ],
    );

    let mut opt_report = OptReport::default();
    let cm = run_cross_module_pass(&mut module, &cat, &mut opt_report);
    assert_eq!(cm.cross_module_inlined, 4);
    assert_eq!(cm.cross_module_rejected_impure, 0);
    assert_eq!(opt_report.calls_inlined, 4);
}

#[test]
fn egraph_cross_range_tracking_and_invalidation_and_telemetry() {
    let mut cat = CrossModuleCatalog::new();
    cat.insert(CrossModuleFnFact {
        name: "nonneg".to_string(),
        effect: EffectClass::Pure,
        readonly_params: vec![],
        noalias_params: false,
        return_range: Some(IntRange {
            min: Some(0),
            max: Some(100),
        }),
        inline_body: None,
    });

    // 1. Int binding gets range; `x / 2` rewrites to `x >> 1` (or `x % 2` -> `x & 1`).
    // 2. Non-Int binding (`Ty::Bool`) must NOT get int range.
    // 3. Reassignment invalidates range so subsequent `x / 2` is NOT rewritten.
    // 4. Plain `x + 1` (no simplification) must NOT increment `egraph_rewrites`.
    let module = empty_module(
        vec![],
        vec![
            PirStmt::Let {
                name: "x".to_string(),
                ty: Ty::Int,
                value: call_i("nonneg", vec![]),
                input: None,
                array: None,
            },
            PirStmt::Let {
                name: "r1".to_string(),
                ty: Ty::Int,
                value: bin_i(BinOp::Rem, var_i("x"), PirExpr::Int(2)),
                input: None,
                array: None,
            },
            PirStmt::Let {
                name: "unchanged".to_string(),
                ty: Ty::Int,
                value: bin_i(BinOp::Add, var_i("x"), PirExpr::Int(1)),
                input: None,
                array: None,
            },
            PirStmt::Assign {
                name: "x".to_string(),
                ty: Ty::Int,
                op: AssignOp::Set,
                value: PirExpr::Int(-5),
                line: 1,
            },
            PirStmt::Let {
                name: "r2".to_string(),
                ty: Ty::Int,
                value: bin_i(BinOp::Rem, var_i("x"), PirExpr::Int(2)),
                input: None,
                array: None,
            },
            PirStmt::Let {
                name: "b".to_string(),
                ty: Ty::Bool,
                value: call_i("nonneg", vec![]),
                input: None,
                array: None,
            },
            PirStmt::Let {
                name: "r3".to_string(),
                ty: Ty::Int,
                value: bin_i(BinOp::Rem, var_i("b"), PirExpr::Int(2)),
                input: None,
                array: None,
            },
        ],
    );

    let mut staged = module.clone();
    let mut pre = OptReport::default();
    let cm = run_cross_module_pass(&mut staged, &cat, &mut pre);
    assert_eq!(cm.cross_module_egraph_rewrites, 1);
    assert_eq!(pre.egraph_rewrites, 1);

    let (_opt_mod, opt_report, cm2) =
        optimize_pir_with_cross_module(&module, &cat).expect("cross-module optimize");
    assert_eq!(cm2.cross_module_egraph_rewrites, 1);
    assert!(opt_report.egraph_rewrites >= 1);
}
