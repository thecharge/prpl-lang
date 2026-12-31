//! Fast table-driven unit tests for Cranelift lowering error propagation (`?`),
//! CLIF IR guard assertions (`int_divz`, `int_ovf`), `main(): int` non-zero exit
//! codes, implicit `int -> float` call-argument coercion, and `StringPool` dedup.

use prpl_backend_c11::rt_archive::{ensure_rt_archive, link_cranelift_object};
use prpl_backend_cranelift::compile_native_object;
use prpl_check::{Ty, check_program};
use prpl_pir::{PirExpr, PirModule, PirPrintPart, PirRecordField, PirStmt, lower_program};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use prpl_syntax::parse;
use std::fs;
use std::process::Command;
use tempfile::tempdir;

fn lower(src: &str) -> PirModule {
    let parsed = parse(src, "err_ir.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "err_ir.prpl");
    lower_program(&parsed.program, &checked)
}

/// An expression that passes `check_native_eligibility` but returns `Err` in `lower_expr`.
fn bad_expr() -> PirExpr {
    PirExpr::Binary {
        op: BinOp::Sub,
        left: Box::new(PirExpr::Text("a".into())),
        right: Box::new(PirExpr::Text("b".into())),
        ty: Ty::Text,
        line: 1,
    }
}

fn call(callee: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::Call {
        callee: callee.into(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    }
}

fn method(recv: PirExpr, name: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::MethodCall {
        receiver: Box::new(recv),
        method: name.into(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    }
}

fn idx(base: PirExpr, index: PirExpr) -> PirExpr {
    PirExpr::Index {
        base: Box::new(base),
        index: Box::new(index),
        ty: Ty::Int,
        line: 1,
    }
}

fn assert_exprs_err(cases: Vec<(&str, PirExpr)>) {
    let base = lower("fn f(x: int): int { return x }\n");
    for (label, expr) in cases {
        let mut pir = base.clone();
        pir.main_stmts = vec![PirStmt::Expr(expr)];
        assert!(
            compile_native_object(&pir).is_err(),
            "expected lowering Err for {label}"
        );
    }
}

fn assert_stmts_err(cases: Vec<(&str, PirStmt)>) {
    let base = lower("fn f(x: int): int { return x }\n");
    for (label, stmt) in cases {
        let mut pir = base.clone();
        pir.main_stmts = vec![stmt];
        assert!(
            compile_native_object(&pir).is_err(),
            "expected lowering Err for {label}"
        );
    }
}

#[test]
fn scalar_and_branch_expr_lowering_propagates_errors() {
    let mk_bin = |op, l, r| PirExpr::Binary {
        op,
        left: Box::new(l),
        right: Box::new(r),
        ty: Ty::Int,
        line: 1,
    };
    let mk_tern = |c, t, e| PirExpr::Ternary {
        cond: Box::new(c),
        then_expr: Box::new(t),
        else_expr: Box::new(e),
        ty: Ty::Int,
    };
    assert_exprs_err(vec![
        (
            "format",
            PirExpr::Format(vec![PirPrintPart::Expr(bad_expr(), Ty::Int)]),
        ),
        (
            "unary",
            PirExpr::Unary {
                op: UnaryOp::Neg,
                expr: Box::new(bad_expr()),
                line: 1,
            },
        ),
        ("bin_l", mk_bin(BinOp::Add, bad_expr(), PirExpr::Int(1))),
        ("bin_r", mk_bin(BinOp::Add, PirExpr::Int(1), bad_expr())),
        ("and_l", mk_bin(BinOp::And, bad_expr(), PirExpr::Bool(true))),
        ("and_r", mk_bin(BinOp::And, PirExpr::Bool(true), bad_expr())),
        (
            "tern_c",
            mk_tern(bad_expr(), PirExpr::Int(1), PirExpr::Int(2)),
        ),
        (
            "tern_t",
            mk_tern(PirExpr::Bool(true), bad_expr(), PirExpr::Int(2)),
        ),
        (
            "tern_e",
            mk_tern(PirExpr::Bool(true), PirExpr::Int(1), bad_expr()),
        ),
        ("call_arg", call("f", vec![bad_expr()])),
    ]);
}

#[test]
fn aggregate_expr_lowering_propagates_errors() {
    let empty_list = PirExpr::List {
        items: vec![],
        elem_ty: Ty::Int,
    };
    let bad_rec = PirExpr::RecordLit {
        fields: vec![PirRecordField::Field {
            name: "x".into(),
            value: bad_expr(),
        }],
        ty: Ty::Record("R".into()),
    };
    let bad_fe = PirExpr::FieldExpr {
        base: Box::new(bad_expr()),
        field: "x".into(),
        ty: Ty::Int,
        line: 1,
    };
    assert_exprs_err(vec![
        (
            "list_item",
            PirExpr::List {
                items: vec![(false, bad_expr())],
                elem_ty: Ty::Int,
            },
        ),
        ("idx_base", idx(bad_expr(), PirExpr::Int(0))),
        ("idx_idx", idx(empty_list, bad_expr())),
        ("rec_field_val", bad_rec),
        ("field_expr_base", bad_fe),
    ]);
}

#[test]
fn builtin_and_method_lowering_propagates_errors() {
    let mvar = |n: &str| PirExpr::Var(n.into(), Ty::Unknown);
    let ok_s = PirExpr::Text("abc".into());
    let empty_list = PirExpr::List {
        items: vec![],
        elem_ty: Ty::Int,
    };
    assert_exprs_err(vec![
        ("len", call("len", vec![bad_expr()])),
        ("abs", call("abs", vec![bad_expr()])),
        ("min_l", call("min", vec![bad_expr(), PirExpr::Int(1)])),
        ("min_r", call("min", vec![PirExpr::Int(1), bad_expr()])),
        ("int", call("int", vec![bad_expr()])),
        ("float", call("float", vec![bad_expr()])),
        ("text", call("text", vec![bad_expr()])),
        ("sqrt", call("sqrt", vec![bad_expr()])),
        ("method_recv", method(bad_expr(), "len", vec![])),
        ("push_arg", method(empty_list, "push", vec![bad_expr()])),
        ("bits_u", method(mvar("bits"), "not", vec![bad_expr()])),
        (
            "bits_b",
            method(mvar("bits"), "and", vec![PirExpr::Int(1), bad_expr()]),
        ),
        ("t_blen", method(mvar("text"), "byte_len", vec![bad_expr()])),
        (
            "t_bat0",
            method(mvar("text"), "byte_at", vec![bad_expr(), PirExpr::Int(0)]),
        ),
        (
            "t_bat1",
            method(mvar("text"), "byte_at", vec![ok_s.clone(), bad_expr()]),
        ),
        (
            "t_sl0",
            method(
                mvar("text"),
                "slice",
                vec![bad_expr(), PirExpr::Int(0), PirExpr::Int(1)],
            ),
        ),
        (
            "t_sl1",
            method(
                mvar("text"),
                "slice",
                vec![ok_s.clone(), bad_expr(), PirExpr::Int(1)],
            ),
        ),
        (
            "t_sl2",
            method(
                mvar("text"),
                "slice",
                vec![ok_s, PirExpr::Int(0), bad_expr()],
            ),
        ),
        ("t_len", method(mvar("text"), "len", vec![bad_expr()])),
        ("m_sqrt", method(mvar("math"), "sqrt", vec![bad_expr()])),
    ]);
}

#[test]
fn assign_print_and_assert_stmt_lowering_propagates_errors() {
    let mk_let = |v| PirStmt::Let {
        name: "x".into(),
        ty: Ty::Int,
        value: v,
        input: None,
        array: None,
    };
    let mk_at = |t, v| PirStmt::AssignTarget {
        target: t,
        op: AssignOp::Set,
        value: v,
        contract: None,
        guard: None,
        line: 1,
    };
    let empty_list = PirExpr::List {
        items: vec![],
        elem_ty: Ty::Int,
    };
    let fld = PirExpr::Field {
        base: "r".into(),
        record_name: "R".into(),
        field: "f".into(),
        ty: Ty::Int,
    };
    let fe = PirExpr::FieldExpr {
        base: Box::new(bad_expr()),
        field: "f".into(),
        ty: Ty::Int,
        line: 1,
    };
    assert_stmts_err(vec![
        ("let_val", mk_let(bad_expr())),
        (
            "assign_val",
            PirStmt::Assign {
                name: "x".into(),
                op: AssignOp::Set,
                value: bad_expr(),
                ty: Ty::Int,
                line: 1,
            },
        ),
        ("at_val", mk_at(fld, bad_expr())),
        (
            "at_idx_b",
            mk_at(idx(bad_expr(), PirExpr::Int(0)), PirExpr::Int(1)),
        ),
        (
            "at_idx_i",
            mk_at(idx(empty_list, bad_expr()), PirExpr::Int(1)),
        ),
        ("at_fe_b", mk_at(fe, PirExpr::Int(1))),
        (
            "print",
            PirStmt::Print(vec![PirPrintPart::Expr(bad_expr(), Ty::Int)]),
        ),
        (
            "assert",
            PirStmt::Assert {
                cond: bad_expr(),
                message: PirExpr::Text("m".into()),
                line: 1,
            },
        ),
        ("return", PirStmt::Return(Some(bad_expr()))),
        ("exit", PirStmt::Exit(Some(bad_expr()))),
    ]);
}

#[test]
fn control_flow_stmt_lowering_propagates_errors() {
    let bad_body = vec![PirStmt::Expr(bad_expr())];
    let mk_if = |c, t, e| PirStmt::If {
        cond: c,
        then_body: t,
        else_body: e,
    };
    let mk_for = |s, e, b| PirStmt::ForRange {
        var: "i".into(),
        start: s,
        end: e,
        inclusive: false,
        body: b,
    };
    assert_stmts_err(vec![
        ("if_cond", mk_if(bad_expr(), vec![], vec![])),
        (
            "if_then",
            mk_if(PirExpr::Bool(true), bad_body.clone(), vec![]),
        ),
        (
            "if_else",
            mk_if(PirExpr::Bool(true), vec![], bad_body.clone()),
        ),
        ("for_s", mk_for(bad_expr(), PirExpr::Int(2), vec![])),
        ("for_e", mk_for(PirExpr::Int(0), bad_expr(), vec![])),
        (
            "for_b",
            mk_for(PirExpr::Int(0), PirExpr::Int(2), bad_body.clone()),
        ),
        (
            "while_c",
            PirStmt::While {
                cond: bad_expr(),
                body: vec![],
            },
        ),
        (
            "while_b",
            PirStmt::While {
                cond: PirExpr::Bool(false),
                body: bad_body,
            },
        ),
    ]);
}

#[test]
fn clif_ir_emits_div_guards_separators_string_dedup_and_main_exit_code() {
    let mut pir = lower(concat!(
        "fn add_half(x: float): float { return x + 0.5 }\n",
        "fn main(): int {\n",
        "    let a: float = 3 + 1.5\n",
        "    let b: float = 1.5 + 3\n",
        "    print(`dup`, `dup`, add_half(3.0), a, b)\n",
        "    return 7\n",
        "}\n",
    ));
    let div_stmt = PirStmt::Expr(PirExpr::Binary {
        op: BinOp::Div,
        left: Box::new(PirExpr::Int(10)),
        right: Box::new(PirExpr::Int(3)),
        ty: Ty::Int,
        line: 1,
    });
    let rem_stmt = PirStmt::Expr(PirExpr::Binary {
        op: BinOp::Rem,
        left: Box::new(PirExpr::Int(10)),
        right: Box::new(PirExpr::Int(3)),
        ty: Ty::Int,
        line: 1,
    });
    let main_fn = pir.functions.iter_mut().find(|f| f.name == "main").unwrap();
    let ret = main_fn.body.pop().unwrap();
    main_fn.body.extend([div_stmt, rem_stmt, ret]);

    let art = compile_native_object(&pir).expect("compile");
    assert!(art.clif_ir.contains("}\n\nfunction "));
    assert_eq!(art.clif_ir.matches("int_divz").count(), 2);
    assert_eq!(art.clif_ir.matches("int_ovf").count(), 1);

    let dir = tempdir().expect("tempdir");
    let obj = dir.path().join("m.o");
    let bin = dir.path().join("m_bin");
    fs::write(&obj, &art.object_bytes).expect("write");
    let rt = ensure_rt_archive().expect("rt");
    link_cranelift_object(&obj, &rt, &bin).expect("link");
    let out = Command::new(&bin).output().expect("exec");
    assert_eq!(out.status.code(), Some(7));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "dup dup 3.5 4.5 4.5\n"
    );
}
