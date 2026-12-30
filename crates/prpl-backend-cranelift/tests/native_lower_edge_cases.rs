//! Targeted Cranelift native lowering edge-case & error-path tests.
//! Covers PIR-constructed builtins (`min`/`max`, `.len()`, `.push()`), `Ty::Unknown`
//! inference paths, record `Field`/`FieldExpr` targets, `if` termination, checked
//! arithmetic overflow/div traps, `main(args)`, and lowering error propagation.

use prpl_backend_c11::rt_archive::{ensure_rt_archive, link_cranelift_object};
use prpl_backend_cranelift::compile_native_object;
use prpl_check::{Ty, check_program};
use prpl_pir::{PirExpr, PirModule, PirPrintPart, PirStmt, lower_program};
use prpl_syntax::ast::{AssignOp, BinOp};
use prpl_syntax::parse;
use std::fs;
use std::process::{Command, Output};
use tempfile::tempdir;

fn lower(src: &str) -> PirModule {
    let parsed = parse(src, "edge.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "edge.prpl");
    lower_program(&parsed.program, &checked)
}

fn compile_and_run(pir: &PirModule, args: &[&str]) -> Output {
    let art = compile_native_object(pir).expect("cranelift compile");
    let dir = tempdir().expect("tempdir");
    let obj = dir.path().join("edge.o");
    let bin = dir.path().join("edge_bin");
    fs::write(&obj, &art.object_bytes).expect("write .o");
    let rt = ensure_rt_archive().expect("rt archive");
    link_cranelift_object(&obj, &rt, &bin).expect("link");
    Command::new(&bin).args(args).output().expect("exec")
}

fn run_ok_stdout(pir: &PirModule, args: &[&str]) -> String {
    let out = compile_and_run(pir, args);
    assert!(
        out.status.success(),
        "failed: status={:?} stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn pir_call(callee: &str, args: Vec<PirExpr>, ret_ty: Ty) -> PirExpr {
    PirExpr::Call {
        callee: callee.into(),
        args,
        ret_ty,
        line: 1,
    }
}

fn pir_method(receiver: PirExpr, method: &str, args: Vec<PirExpr>, ret_ty: Ty) -> PirExpr {
    PirExpr::MethodCall {
        receiver: Box::new(receiver),
        method: method.into(),
        args,
        ret_ty,
        line: 1,
    }
}

fn pir_print(expr: PirExpr, ty: Ty) -> PirStmt {
    PirStmt::Print(vec![PirPrintPart::Expr(expr, ty)])
}

#[test]
fn pir_minmax_empty_format_and_text_len_methods() {
    let mut pir = lower("fn main(): int { return 0 }\n");
    let min_i = pir_call("min", vec![PirExpr::Int(9), PirExpr::Int(3)], Ty::Int);
    let max_i = pir_call("max", vec![PirExpr::Int(9), PirExpr::Int(3)], Ty::Int);
    let min_f = pir_call(
        "min",
        vec![PirExpr::Float(4.5), PirExpr::Float(1.5)],
        Ty::Float,
    );
    let max_f = pir_call(
        "max",
        vec![PirExpr::Float(4.5), PirExpr::Float(1.5)],
        Ty::Float,
    );
    let min_m = pir_call("min", vec![PirExpr::Int(2), PirExpr::Float(1.5)], Ty::Float);
    let t_len = pir_method(
        PirExpr::Var("text".into(), Ty::Unknown),
        "len",
        vec![PirExpr::Text("abc".into())],
        Ty::Int,
    );
    let r_len = pir_method(PirExpr::Text("abcd".into()), "len", vec![], Ty::Int);
    let idiv = PirExpr::Binary {
        op: BinOp::Div,
        left: Box::new(PirExpr::Int(17)),
        right: Box::new(PirExpr::Int(5)),
        ty: Ty::Unknown,
        line: 1,
    };
    pir.functions[0].body = vec![
        pir_print(min_i, Ty::Int),
        pir_print(max_i, Ty::Int),
        pir_print(min_f, Ty::Float),
        pir_print(max_f, Ty::Float),
        pir_print(min_m, Ty::Float),
        pir_print(PirExpr::Format(vec![]), Ty::Text),
        pir_print(t_len, Ty::Int),
        pir_print(r_len, Ty::Int),
        pir_print(idiv, Ty::Int),
        PirStmt::Return(Some(PirExpr::Int(0))),
    ];
    assert_eq!(run_ok_stdout(&pir, &[]), "3\n9\n1.5\n4.5\n1.5\n\n3\n4\n3\n");
}

#[test]
fn pir_unknown_list_push_len_and_float_index() {
    let mut pir = lower("fn main(): int { return 0 }\n");
    let list_ty = Ty::List(Box::new(Ty::Int));
    let flt_list_ty = Ty::List(Box::new(Ty::Float));
    let mk_let = |name: &str, ty: Ty, value: PirExpr| PirStmt::Let {
        name: name.into(),
        ty,
        value,
        input: None,
        array: None,
    };
    let xs_var = PirExpr::Var("xs".into(), list_ty.clone());
    let fs_var = PirExpr::Var("fs".into(), flt_list_ty.clone());
    pir.functions[0].body = vec![
        mk_let(
            "xs",
            list_ty,
            PirExpr::List {
                items: vec![(false, PirExpr::Int(10))],
                elem_ty: Ty::Unknown,
            },
        ),
        PirStmt::Expr(pir_method(
            xs_var.clone(),
            "push",
            vec![PirExpr::Int(20)],
            Ty::Void,
        )),
        pir_print(pir_method(xs_var, "len", vec![], Ty::Int), Ty::Int),
        mk_let(
            "fs",
            flt_list_ty,
            PirExpr::List {
                items: vec![(false, PirExpr::Float(1.5))],
                elem_ty: Ty::Unknown,
            },
        ),
        PirStmt::Expr(pir_method(
            fs_var.clone(),
            "push",
            vec![PirExpr::Float(2.5)],
            Ty::Void,
        )),
        pir_print(
            PirExpr::Index {
                base: Box::new(fs_var),
                index: Box::new(PirExpr::Int(1)),
                ty: Ty::Unknown,
                line: 1,
            },
            Ty::Float,
        ),
        PirStmt::Return(Some(PirExpr::Int(0))),
    ];
    assert_eq!(run_ok_stdout(&pir, &[]), "2\n2.5\n");
}

#[test]
fn pir_record_field_and_field_expr_assign_targets_and_if_termination() {
    let src = concat!(
        "type Boxed = { v: int }\n",
        "fn mk(n: int): Boxed {\n",
        "    let b: Boxed = { v: n }\n",
        "    return b\n",
        "}\n",
        "fn pick(flag: bool): int {\n",
        "    if flag { return 11 } else { return 22 }\n",
        "}\n",
        "fn main(args: text[]): int {\n",
        "    let mut b: Boxed = mk(5)\n",
        "    print(pick(true), pick(false), len(args))\n",
        "    return 0\n",
        "}\n",
    );
    let mut pir = lower(src);
    let main_fn = pir.functions.iter_mut().find(|f| f.name == "main").unwrap();
    let rec_ty = Ty::Record("Boxed".into());
    let field_set = PirStmt::AssignTarget {
        target: PirExpr::Field {
            base: "b".into(),
            record_name: "Boxed".into(),
            field: "v".into(),
            ty: Ty::Int,
        },
        op: AssignOp::Add,
        value: PirExpr::Int(7),
        contract: None,
        guard: None,
        line: 1,
    };
    let field_expr_set = PirStmt::AssignTarget {
        target: PirExpr::FieldExpr {
            base: Box::new(PirExpr::Var("b".into(), rec_ty)),
            field: "v".into(),
            ty: Ty::Int,
            line: 1,
        },
        op: AssignOp::Add,
        value: PirExpr::Int(3),
        contract: None,
        guard: None,
        line: 1,
    };
    let print_v = pir_print(
        PirExpr::Field {
            base: "b".into(),
            record_name: "Boxed".into(),
            field: "v".into(),
            ty: Ty::Int,
        },
        Ty::Int,
    );
    let ret = main_fn.body.pop().unwrap();
    main_fn
        .body
        .extend([field_set, field_expr_set, print_v, ret]);

    let out = run_ok_stdout(&pir, &["arg1", "arg2"]);
    assert_eq!(out, "11 22 2\n15\n");
}

#[test]
fn overflow_div_zero_and_non_text_assert_trap_cleanly() {
    let bin_trap = |op, l, r| {
        pir_print(
            PirExpr::Binary {
                op,
                left: Box::new(PirExpr::Int(l)),
                right: Box::new(PirExpr::Int(r)),
                ty: Ty::Int,
                line: 1,
            },
            Ty::Int,
        )
    };
    let traps: Vec<(&str, PirStmt)> = vec![
        ("add_ovf", bin_trap(BinOp::Add, i64::MAX, 1)),
        ("sub_ovf", bin_trap(BinOp::Sub, i64::MIN, 1)),
        ("mul_ovf", bin_trap(BinOp::Mul, i64::MAX, 2)),
        ("div_zero", bin_trap(BinOp::Div, 10, 0)),
        ("div_min_neg1", bin_trap(BinOp::Div, i64::MIN, -1)),
        (
            "assert_non_text_msg",
            PirStmt::Assert {
                cond: PirExpr::Bool(false),
                message: PirExpr::Int(0),
                line: 1,
            },
        ),
    ];
    for (label, stmt) in traps {
        let mut pir = lower("fn main(): int { return 0 }\n");
        pir.functions[0].body = vec![stmt, PirStmt::Return(Some(PirExpr::Int(0)))];
        let out = compile_and_run(&pir, &[]);
        assert!(!out.status.success(), "{label} should trap/exit non-zero");
    }
}

#[test]
fn lowering_errors_propagate_cleanly_without_panicking() {
    let err_cases: Vec<(&str, PirStmt)> = vec![
        ("skip_outside_loop", PirStmt::Skip),
        ("stop_outside_loop", PirStmt::Stop),
        (
            "text_sub_binop",
            PirStmt::Expr(PirExpr::Binary {
                op: BinOp::Sub,
                left: Box::new(PirExpr::Text("a".into())),
                right: Box::new(PirExpr::Text("b".into())),
                ty: Ty::Text,
                line: 1,
            }),
        ),
        (
            "field_assign_non_record",
            PirStmt::AssignTarget {
                target: PirExpr::FieldExpr {
                    base: Box::new(PirExpr::Int(1)),
                    field: "x".into(),
                    ty: Ty::Int,
                    line: 1,
                },
                op: AssignOp::Set,
                value: PirExpr::Int(2),
                contract: None,
                guard: None,
                line: 1,
            },
        ),
        (
            "unknown_record_field",
            PirStmt::Expr(PirExpr::Field {
                base: "r".into(),
                record_name: "Missing".into(),
                field: "nope".into(),
                ty: Ty::Int,
            }),
        ),
    ];
    for (label, stmt) in err_cases {
        let mut pir = lower("fn main(): int { return 0 }\n");
        pir.functions[0].body = vec![stmt, PirStmt::Return(Some(PirExpr::Int(0)))];
        assert!(
            compile_native_object(&pir).is_err(),
            "expected lowering error for {label}"
        );
    }
}
