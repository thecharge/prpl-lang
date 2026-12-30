//! Exhaustive unit tests for `check_native_eligibility` fail-closed validation.

use prpl_backend_cranelift::{check_native_eligibility, compile_native_object};
use prpl_check::{Ty, WaitKind, check_program};
use prpl_pir::{PirExpr, PirFn, PirModule, PirPrintPart, PirRecordField, PirStmt, lower_program};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use prpl_syntax::parse;

fn lower(src: &str) -> PirModule {
    let parsed = parse(src, "elig.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "elig.prpl");
    lower_program(&parsed.program, &checked)
}

fn base_module() -> PirModule {
    lower("fn ok(x: int): int { return x }\nprint(ok(1))\n")
}

fn with_fn_mut(mutate: impl FnOnce(&mut PirFn)) -> PirModule {
    let mut m = base_module();
    mutate(&mut m.functions[0]);
    m
}

fn with_main_stmt(stmt: PirStmt) -> PirModule {
    let mut m = base_module();
    m.main_stmts = vec![stmt];
    m
}

fn bad_expr() -> PirExpr {
    PirExpr::Var("bad".into(), Ty::Decimal)
}

fn assign_target(target: PirExpr, value: PirExpr) -> PirStmt {
    PirStmt::AssignTarget {
        target,
        op: AssignOp::Set,
        value,
        contract: None,
        guard: None,
        line: 1,
    }
}

fn method_call(receiver: PirExpr, method: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::MethodCall {
        receiver: Box::new(receiver),
        method: method.into(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    }
}

fn assert_stmts_rejected(cases: Vec<(&str, PirStmt)>) {
    for (label, stmt) in cases {
        assert!(
            check_native_eligibility(&with_main_stmt(stmt)).is_err(),
            "expected rejection for {label}"
        );
    }
}

fn assert_exprs_rejected(cases: Vec<(&str, PirExpr)>) {
    for (label, expr) in cases {
        assert!(
            check_native_eligibility(&with_main_stmt(PirStmt::Expr(expr))).is_err(),
            "expected rejection for {label}"
        );
    }
}

#[test]
fn rejects_unsupported_function_modifiers_and_signatures() {
    assert!(check_native_eligibility(&base_module()).is_ok());

    let cases: Vec<(&str, PirModule)> = vec![
        ("gpu", with_fn_mut(|f| f.is_gpu = true)),
        ("generator", with_fn_mut(|f| f.is_generator = true)),
        ("may_wait", with_fn_mut(|f| f.wait_kind = WaitKind::MayWait)),
        ("isolated", with_fn_mut(|f| f.is_isolated = true)),
        ("checkpoint", with_fn_mut(|f| f.is_checkpoint = true)),
        ("rest_param", with_fn_mut(|f| f.has_rest_param = true)),
        ("mut_param", with_fn_mut(|f| f.mut_params = vec![true])),
        (
            "default_param",
            with_fn_mut(|f| f.param_defaults = vec![Some(PirExpr::Int(1))]),
        ),
        ("bad_param_ty", with_fn_mut(|f| f.params[0].1 = Ty::Decimal)),
        (
            "bad_list_param_ty",
            with_fn_mut(|f| f.params[0].1 = Ty::List(Box::new(Ty::Decimal))),
        ),
        ("bad_ret_ty", with_fn_mut(|f| f.ret = Ty::Data)),
        (
            "bad_fn_body",
            with_fn_mut(|f| f.body = vec![PirStmt::Expr(bad_expr())]),
        ),
    ];
    for (label, m) in cases {
        assert!(
            check_native_eligibility(&m).is_err(),
            "expected rejection for {label}"
        );
    }

    let ok_list = with_fn_mut(|f| f.params[0].1 = Ty::List(Box::new(Ty::Int)));
    assert!(check_native_eligibility(&ok_list).is_ok());
}

#[test]
fn rejects_unsupported_bindings_and_assign_targets() {
    let list_var = PirExpr::Var("xs".into(), Ty::List(Box::new(Ty::Int)));
    let rec_field = PirExpr::Field {
        base: "r".into(),
        record_name: "R".into(),
        field: "x".into(),
        ty: Ty::Int,
    };
    let mk_let = |ty, value| PirStmt::Let {
        name: "a".into(),
        ty,
        value,
        input: None,
        array: None,
    };
    let mk_idx = |base, index| PirExpr::Index {
        base: Box::new(base),
        index: Box::new(index),
        ty: Ty::Int,
        line: 1,
    };
    let bad_field_expr = PirExpr::FieldExpr {
        base: Box::new(bad_expr()),
        field: "x".into(),
        ty: Ty::Int,
        line: 1,
    };
    assert_stmts_rejected(vec![
        ("let_bad_ty", mk_let(Ty::Decimal, PirExpr::Int(1))),
        ("let_bad_val", mk_let(Ty::Int, bad_expr())),
        (
            "assign_bad_val",
            PirStmt::Assign {
                name: "a".into(),
                op: AssignOp::Set,
                value: bad_expr(),
                ty: Ty::Int,
                line: 1,
            },
        ),
        (
            "target_bad",
            assign_target(PirExpr::Int(0), PirExpr::Int(1)),
        ),
        (
            "target_idx_base",
            assign_target(mk_idx(bad_expr(), PirExpr::Int(0)), PirExpr::Int(1)),
        ),
        (
            "target_idx_idx",
            assign_target(mk_idx(list_var, bad_expr()), PirExpr::Int(1)),
        ),
        (
            "target_field_expr",
            assign_target(bad_field_expr, PirExpr::Int(1)),
        ),
        (
            "target_field_val",
            assign_target(rec_field.clone(), bad_expr()),
        ),
    ]);
    assert!(
        check_native_eligibility(&with_main_stmt(assign_target(rec_field, PirExpr::Int(1))))
            .is_ok()
    );
}

#[test]
fn rejects_unsupported_prints_and_asserts() {
    assert_stmts_rejected(vec![
        (
            "print_bad_ty",
            PirStmt::Print(vec![PirPrintPart::Expr(
                PirExpr::Int(1),
                Ty::List(Box::new(Ty::Int)),
            )]),
        ),
        (
            "print_bad_expr",
            PirStmt::Print(vec![PirPrintPart::Expr(bad_expr(), Ty::Int)]),
        ),
        (
            "assert_bad_cond",
            PirStmt::Assert {
                cond: bad_expr(),
                message: PirExpr::Text("m".into()),
                line: 1,
            },
        ),
        (
            "assert_bad_msg",
            PirStmt::Assert {
                cond: PirExpr::Bool(true),
                message: bad_expr(),
                line: 1,
            },
        ),
    ]);
}

#[test]
fn rejects_unsupported_if_and_for_statements() {
    let bad_body = vec![PirStmt::Expr(bad_expr())];
    let mk_if = |cond, then_body, else_body| PirStmt::If {
        cond,
        then_body,
        else_body,
    };
    let mk_for = |start, end, body| PirStmt::ForRange {
        var: "i".into(),
        start,
        end,
        inclusive: false,
        body,
    };
    assert_stmts_rejected(vec![
        ("if_cond", mk_if(bad_expr(), vec![], vec![])),
        (
            "if_then",
            mk_if(PirExpr::Bool(true), bad_body.clone(), vec![]),
        ),
        (
            "if_else",
            mk_if(PirExpr::Bool(true), vec![], bad_body.clone()),
        ),
        ("for_start", mk_for(bad_expr(), PirExpr::Int(5), vec![])),
        ("for_end", mk_for(PirExpr::Int(0), bad_expr(), vec![])),
        (
            "for_body",
            mk_for(PirExpr::Int(0), PirExpr::Int(5), bad_body),
        ),
    ]);
}

#[test]
fn rejects_unsupported_loops_returns_exits_and_yields() {
    let bad_body = vec![PirStmt::Expr(bad_expr())];
    assert_stmts_rejected(vec![
        (
            "while_cond",
            PirStmt::While {
                cond: bad_expr(),
                body: vec![],
            },
        ),
        (
            "while_body",
            PirStmt::While {
                cond: PirExpr::Bool(false),
                body: bad_body.clone(),
            },
        ),
        ("forever_body", PirStmt::Forever { body: bad_body }),
        ("return_bad", PirStmt::Return(Some(bad_expr()))),
        ("exit_bad", PirStmt::Exit(Some(bad_expr()))),
        ("unsupported_yield", PirStmt::Yield(PirExpr::Int(1))),
    ]);
    for ok_stmt in [
        PirStmt::Skip,
        PirStmt::Stop,
        PirStmt::Return(None),
        PirStmt::Exit(None),
        PirStmt::Forever {
            body: vec![PirStmt::Stop],
        },
    ] {
        assert!(check_native_eligibility(&with_main_stmt(ok_stmt)).is_ok());
    }
}

#[test]
fn rejects_unsupported_scalar_and_index_expressions() {
    let list_var = PirExpr::Var("xs".into(), Ty::List(Box::new(Ty::Int)));
    let mk_bin = |l, r| PirExpr::Binary {
        op: BinOp::Add,
        left: Box::new(l),
        right: Box::new(r),
        ty: Ty::Int,
        line: 1,
    };
    let mk_idx = |base, index| PirExpr::Index {
        base: Box::new(base),
        index: Box::new(index),
        ty: Ty::Int,
        line: 1,
    };
    let mk_tern = |c, t, e| PirExpr::Ternary {
        cond: Box::new(c),
        then_expr: Box::new(t),
        else_expr: Box::new(e),
        ty: Ty::Int,
    };
    assert_exprs_rejected(vec![
        ("var_bad_ty", bad_expr()),
        (
            "format_bad",
            PirExpr::Format(vec![PirPrintPart::Expr(bad_expr(), Ty::Int)]),
        ),
        (
            "unary_bad",
            PirExpr::Unary {
                op: UnaryOp::Neg,
                expr: Box::new(bad_expr()),
                line: 1,
            },
        ),
        (
            "field_expr_bad",
            PirExpr::FieldExpr {
                base: Box::new(bad_expr()),
                field: "a".into(),
                ty: Ty::Int,
                line: 1,
            },
        ),
        ("bin_left", mk_bin(bad_expr(), PirExpr::Int(1))),
        ("bin_right", mk_bin(PirExpr::Int(1), bad_expr())),
        ("idx_base", mk_idx(bad_expr(), PirExpr::Int(0))),
        ("idx_idx", mk_idx(list_var, bad_expr())),
        (
            "tern_cond",
            mk_tern(bad_expr(), PirExpr::Int(1), PirExpr::Int(2)),
        ),
        (
            "tern_then",
            mk_tern(PirExpr::Bool(true), bad_expr(), PirExpr::Int(2)),
        ),
        (
            "tern_else",
            mk_tern(PirExpr::Bool(true), PirExpr::Int(1), bad_expr()),
        ),
    ]);
}

#[test]
fn rejects_unsupported_list_record_and_lambda_expressions() {
    let mk_list = |items, elem_ty| PirExpr::List { items, elem_ty };
    let mk_rec = |fields| PirExpr::RecordLit {
        fields,
        ty: Ty::Record("R".into()),
    };
    assert_exprs_rejected(vec![
        ("list_elem_ty", mk_list(vec![], Ty::Decimal)),
        (
            "list_spread",
            mk_list(vec![(true, PirExpr::Int(1))], Ty::Int),
        ),
        ("list_item", mk_list(vec![(false, bad_expr())], Ty::Int)),
        (
            "rec_spread",
            mk_rec(vec![PirRecordField::Spread(PirExpr::Int(1))]),
        ),
        (
            "rec_field",
            mk_rec(vec![PirRecordField::Field {
                name: "x".into(),
                value: bad_expr(),
            }]),
        ),
        (
            "lambda",
            PirExpr::Lambda {
                params: vec![],
                body: vec![],
                ret_ty: Ty::Void,
            },
        ),
    ]);
    for ok_expr in [
        PirExpr::Var("u".into(), Ty::Unknown),
        mk_list(vec![], Ty::Unknown),
    ] {
        assert!(check_native_eligibility(&with_main_stmt(PirStmt::Expr(ok_expr))).is_ok());
    }
}

#[test]
fn rejects_unsupported_calls_methods_and_propagates_compile_errors() {
    let mod_var = |name: &str| PirExpr::Var(name.into(), Ty::Unknown);
    let list_var = PirExpr::Var("xs".into(), Ty::List(Box::new(Ty::Int)));
    let mk_call = |callee: &str, args| PirExpr::Call {
        callee: callee.into(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    };
    assert_exprs_rejected(vec![
        ("call_unknown", mk_call("nonexistent", vec![])),
        ("call_bad_arg", mk_call("abs", vec![bad_expr()])),
        (
            "bits_bogus",
            method_call(mod_var("bits"), "bogus", vec![PirExpr::Int(1)]),
        ),
        (
            "text_bogus",
            method_call(mod_var("text"), "bogus", vec![PirExpr::Text("a".into())]),
        ),
        (
            "math_bogus",
            method_call(mod_var("math"), "bogus", vec![PirExpr::Float(1.0)]),
        ),
        ("bad_recv", method_call(bad_expr(), "len", vec![])),
        ("list_pop", method_call(list_var, "pop", vec![])),
        (
            "method_arg",
            method_call(mod_var("bits"), "not", vec![bad_expr()]),
        ),
    ]);

    let mut bad_pir = base_module();
    bad_pir.functions[0].param_defaults.push(None);
    assert!(compile_native_object(&bad_pir).is_err());

    let inelig = with_fn_mut(|f| f.is_gpu = true);
    assert!(compile_native_object(&inelig).is_err());
}
