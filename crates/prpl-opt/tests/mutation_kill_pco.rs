//! Mutation-killing unit tests for `prpl_opt::pco`.

use prpl_opt::{OptEvidence, OptKind, PcoLedger, certify_module};
use prpl_pir::{
    CompilerMarkers, PirBuildMeta, PirExpr, PirFn, PirModule, PirStmt, array::ArraySignature,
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

fn idx(base: PirExpr, index: PirExpr) -> PirExpr {
    PirExpr::Index {
        base: Box::new(base),
        index: Box::new(index),
        ty: Ty::Int,
        line: 1,
    }
}

fn simple_fn(
    name: &str,
    params: Vec<(&str, Ty)>,
    mut_params: Vec<bool>,
    body: Vec<PirStmt>,
) -> PirFn {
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
        mut_params,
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
fn pco_ledger_json_two_certificates_and_exact_site_ids() {
    let mut ledger = PcoLedger::new();
    ledger.select_if_proved(
        OptKind::RegionRewind,
        "f",
        "loop#0",
        OptEvidence::Proved,
        "a",
    );
    ledger.select_if_proved(
        OptKind::BoundsCheckElision,
        "f",
        "index#1",
        OptEvidence::Unknown,
        "b",
    );
    let json = ledger.to_json();
    assert!(json.contains("    {\n      \"kind\": \"RegionRewind\""));
    assert!(json.contains("    },\n    {\n      \"kind\": \"BoundsCheckElision\""));
    assert!(!json.contains("[\n,\n"));

    let pir = empty_module(vec![], vec![PirStmt::Expr(idx(var_l("xs"), var_i("i")))]);
    let out = certify_module(&pir);
    assert_eq!(out.certificates.len(), 1);
    assert_eq!(out.certificates[0].site, "index#0");
    assert_eq!(out.certificates[0].function, "<main>");
}

#[test]
fn certify_stmt_traverses_all_loop_headers_assert_and_nested_index() {
    let xs_i = idx(var_l("xs"), var_i("i"));
    let pir = empty_module(
        vec![],
        vec![
            PirStmt::ForRange {
                var: "k".to_string(),
                start: xs_i.clone(),
                end: xs_i.clone(),
                inclusive: false,
                body: vec![],
            },
            PirStmt::ForEach {
                pat_names: vec!["e".to_string()],
                iter: xs_i.clone(),
                cap: None,
                body: vec![],
            },
            PirStmt::CapFor {
                var: "k".to_string(),
                start: xs_i.clone(),
                end: xs_i.clone(),
                inclusive: false,
                cap: 4,
                body: vec![],
            },
            PirStmt::Forever {
                body: vec![PirStmt::Expr(xs_i.clone())],
            },
            PirStmt::If {
                cond: xs_i.clone(),
                then_body: vec![],
                else_body: vec![],
            },
            PirStmt::Assert {
                cond: xs_i.clone(),
                message: xs_i.clone(),
                line: 1,
            },
            // Nested index inside base and index + Binary walk_expr
            PirStmt::Expr(PirExpr::Binary {
                op: BinOp::Add,
                left: Box::new(idx(
                    idx(var_l("mat"), var_i("r")),
                    idx(var_l("ix"), var_i("c")),
                )),
                right: Box::new(PirExpr::Int(1)),
                ty: Ty::Int,
                line: 1,
            }),
        ],
    );
    let ledger = certify_module(&pir);
    let bce = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::BoundsCheckElision)
        .count();
    // 2 (ForRange) + 1 (ForEach) + 2 (CapFor) + 1 (Forever) + 1 (If) + 2 (Assert) + 3 (nested) = 12
    assert_eq!(bce, 12);
    let rewinds = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::RegionRewind)
        .count();
    assert_eq!(rewinds, 4);
}

#[test]
fn bounds_elision_guards_inclusive_start_shadowing_len_and_mutation() {
    let mut_second = simple_fn(
        "mut_second",
        vec![("a", list_ty()), ("b", list_ty())],
        vec![false, true],
        vec![PirStmt::Return(Some(PirExpr::Int(0)))],
    );

    let len_call = |name: &str, callee: &str| PirExpr::Call {
        callee: callee.to_string(),
        args: vec![var_l(name)],
        ret_ty: Ty::Int,
        line: 1,
    };
    let len_method = |name: &str, method: &str, args: Vec<PirExpr>| PirExpr::MethodCall {
        receiver: Box::new(var_l(name)),
        method: method.to_string(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    };

    let pir = empty_module(
        vec![mut_second],
        vec![
            // 1. Proved: 0..len(xs) with non-mutating AssignTarget on other & push on other & mut_second(xs, other)
            PirStmt::ForRange {
                var: "i".to_string(),
                start: PirExpr::Int(0),
                end: len_call("xs", "len"),
                inclusive: false,
                body: vec![
                    PirStmt::AssignTarget {
                        target: idx(var_l("other"), PirExpr::Int(0)),
                        op: AssignOp::Set,
                        value: PirExpr::Int(1),
                        contract: None,
                        guard: None,
                        line: 1,
                    },
                    PirStmt::Expr(len_method("other", "push", vec![PirExpr::Int(1)])),
                    PirStmt::Expr(PirExpr::Call {
                        callee: "mut_second".to_string(),
                        args: vec![var_l("xs"), var_l("other")],
                        ret_ty: Ty::Int,
                        line: 1,
                    }),
                    PirStmt::Expr(idx(var_l("xs"), var_i("i"))),
                    // Wrong array bound (ys != xs) -> NOT proved
                    PirStmt::Expr(idx(var_l("ys"), var_i("i"))),
                    // Nested loop shadowing `i` with start=1 -> outer bound for `i` must be removed
                    PirStmt::ForRange {
                        var: "i".to_string(),
                        start: PirExpr::Int(1),
                        end: len_call("xs", "len"),
                        inclusive: false,
                        body: vec![PirStmt::Expr(idx(var_l("xs"), var_i("i")))],
                    },
                ],
            },
            // 1b. Mutating `xs` via mut_second(other, xs) -> bound invalidated
            PirStmt::ForRange {
                var: "i".to_string(),
                start: PirExpr::Int(0),
                end: len_call("xs", "len"),
                inclusive: false,
                body: vec![
                    PirStmt::Expr(PirExpr::Call {
                        callee: "mut_second".to_string(),
                        args: vec![var_l("other"), var_l("xs")],
                        ret_ty: Ty::Int,
                        line: 1,
                    }),
                    PirStmt::Expr(idx(var_l("xs"), var_i("i"))),
                ],
            },
        ],
    );
    let ledger = certify_module(&pir);
    let bce: Vec<bool> = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::BoundsCheckElision)
        .map(|c| c.selected)
        .collect();
    assert_eq!(bce, vec![false, true, false, false, false]);
}

#[test]
fn bounds_elision_guards_inclusive_len_variants_and_mutated_induction() {
    let len_call = |name: &str, callee: &str| PirExpr::Call {
        callee: callee.to_string(),
        args: vec![var_l(name)],
        ret_ty: Ty::Int,
        line: 1,
    };
    let len_method = |name: &str, method: &str, args: Vec<PirExpr>| PirExpr::MethodCall {
        receiver: Box::new(var_l(name)),
        method: method.to_string(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    };
    let pir = empty_module(
        vec![],
        vec![
            // 2. Inclusive 0..=xs.len() -> NOT proved
            PirStmt::ForRange {
                var: "j".to_string(),
                start: PirExpr::Int(0),
                end: len_method("xs", "len", vec![]),
                inclusive: true,
                body: vec![PirStmt::Expr(idx(var_l("xs"), var_i("j")))],
            },
            // 3. Proved via xs.len() with empty args
            PirStmt::ForRange {
                var: "k".to_string(),
                start: PirExpr::Int(0),
                end: len_method("xs", "len", vec![]),
                inclusive: false,
                body: vec![PirStmt::Expr(idx(var_l("xs"), var_i("k")))],
            },
            // 4. Not proved: xs.len(1) non-empty args
            PirStmt::ForRange {
                var: "m".to_string(),
                start: PirExpr::Int(0),
                end: len_method("xs", "len", vec![PirExpr::Int(1)]),
                inclusive: false,
                body: vec![PirStmt::Expr(idx(var_l("xs"), var_i("m")))],
            },
            // 5. Not proved: non-len callee
            PirStmt::ForRange {
                var: "n".to_string(),
                start: PirExpr::Int(0),
                end: len_call("xs", "not_len"),
                inclusive: false,
                body: vec![PirStmt::Expr(idx(var_l("xs"), var_i("n")))],
            },
            // 6. Not proved: induction var mutated in body
            PirStmt::ForRange {
                var: "p".to_string(),
                start: PirExpr::Int(0),
                end: len_call("xs", "len"),
                inclusive: false,
                body: vec![
                    PirStmt::Assign {
                        name: "p".to_string(),
                        ty: Ty::Int,
                        op: AssignOp::Set,
                        value: PirExpr::Int(0),
                        line: 1,
                    },
                    PirStmt::Expr(idx(var_l("xs"), var_i("p"))),
                ],
            },
        ],
    );

    let ledger = certify_module(&pir);
    let bce: Vec<bool> = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::BoundsCheckElision)
        .map(|c| c.selected)
        .collect();
    assert_eq!(bce, vec![false, true, false, false, false]);
}

#[test]
fn stream_stage_purity_and_for_expr_certification() {
    let pir = empty_module(
        vec![],
        vec![
            // Non-stream call must NOT emit PureStreamFusion cert
            PirStmt::Expr(PirExpr::Call {
                callee: "not_a_stream".to_string(),
                args: vec![PirExpr::Int(1)],
                ret_ty: Ty::Int,
                line: 1,
            }),
            // Pure method stream stage with pure builtin `len` and nested stream `filter` -> selected=true
            PirStmt::Expr(PirExpr::MethodCall {
                receiver: Box::new(var_l("xs")),
                method: "map".to_string(),
                args: vec![
                    PirExpr::MethodCall {
                        receiver: Box::new(var_l("xs")),
                        method: "len".to_string(),
                        args: vec![],
                        ret_ty: Ty::Int,
                        line: 1,
                    },
                    PirExpr::MethodCall {
                        receiver: Box::new(var_l("xs")),
                        method: "filter".to_string(),
                        args: vec![PirExpr::Int(1)],
                        ret_ty: list_ty(),
                        line: 1,
                    },
                ],
                ret_ty: list_ty(),
                line: 1,
            }),
            // Impure method stream stage with impure call arg -> selected=false
            PirStmt::Expr(PirExpr::MethodCall {
                receiver: Box::new(var_l("xs")),
                method: "map".to_string(),
                args: vec![PirExpr::Call {
                    callee: "unknown_io".to_string(),
                    args: vec![],
                    ret_ty: Ty::Int,
                    line: 1,
                }],
                ret_ty: list_ty(),
                line: 1,
            }),
            // Impure method stream stage with impure builtin `push` -> selected=false
            PirStmt::Expr(PirExpr::MethodCall {
                receiver: Box::new(var_l("xs")),
                method: "map".to_string(),
                args: vec![PirExpr::MethodCall {
                    receiver: Box::new(var_l("xs")),
                    method: "push".to_string(),
                    args: vec![PirExpr::Int(1)],
                    ret_ty: Ty::Void,
                    line: 1,
                }],
                ret_ty: list_ty(),
                line: 1,
            }),
        ],
    );
    let ledger = certify_module(&pir);
    let streams: Vec<bool> = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::PureStreamFusion)
        .map(|c| c.selected)
        .collect();
    assert_eq!(streams, vec![true, true, false, false]);
}

#[test]
fn for_expr_certifies_inner_index_and_rejects_impure_assign() {
    let pir = empty_module(
        vec![],
        vec![PirStmt::Expr(PirExpr::ForExpr(
            Box::new(PirStmt::Assign {
                name: "g".to_string(),
                ty: Ty::Int,
                op: AssignOp::Set,
                value: idx(var_l("xs"), var_i("i")),
                line: 1,
            }),
            1,
        ))],
    );
    let ledger = certify_module(&pir);
    let streams: Vec<bool> = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::PureStreamFusion)
        .map(|c| c.selected)
        .collect();
    assert_eq!(streams, vec![false]);
    assert_eq!(
        ledger
            .certificates
            .iter()
            .filter(|c| c.kind == OptKind::BoundsCheckElision)
            .count(),
        1
    );
}
