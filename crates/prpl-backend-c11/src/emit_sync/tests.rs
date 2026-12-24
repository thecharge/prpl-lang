//! Check runtime calls, field access and control flow before executing generated loops.
use super::*;

#[test]
fn assignments_keep_checked_integers_and_native_float_math() {
    let mut code = String::new();
    emit_assign(
        &mut code,
        "",
        "n",
        AssignOp::Sub,
        &PirExpr::Int(1),
        &Ty::Int,
        19,
    );
    emit_scalar_assignment(&mut code, "", "f", AssignOp::Add, "0.5", false, 21);
    assert_eq!(
        code,
        "prpl_v_n = prpl_sub_i64(prpl_v_n, INT64_C(1), 19);\nf += 0.5;\n"
    );
    for (op, function) in [
        (BinOp::Add, "add"),
        (BinOp::Sub, "sub"),
        (BinOp::Mul, "mul"),
        (BinOp::Div, "div"),
        (BinOp::Rem, "rem"),
        (BinOp::Pow, "pow"),
    ] {
        let code = emit_binary_expr(op, &PirExpr::Int(3), &PirExpr::Int(2), &Ty::Int, 19, "");
        assert_eq!(
            code,
            format!("prpl_{function}_i64(INT64_C(3), INT64_C(2), 19)")
        );
    }
    assert_eq!(
        emit_binary_expr(
            BinOp::Add,
            &PirExpr::Float(1.0),
            &PirExpr::Float(2.0),
            &Ty::Float,
            0,
            ""
        ),
        "((1.0) + (2.0))"
    );
    assert_eq!(
        emit_unary_with_prefix(UnaryOp::Not, &PirExpr::Bool(false), "", 1),
        "(!(false))"
    );
}

#[test]
fn text_comparisons_and_fault_locations_keep_their_operands() {
    let text = PirExpr::Text("x".into());
    for (op, symbol) in [(BinOp::Eq, "=="), (BinOp::Ne, "!=")] {
        assert_eq!(
            emit_binary_expr(op, &text, &text, &Ty::Bool, 0, ""),
            format!("(strcmp(\"x\", \"x\") {symbol} 0)")
        );
    }
    assert_eq!(
        emit_call_expr("div", &[PirExpr::Int(2), PirExpr::Int(0)], "", 17),
        "prpl_div_i64(INT64_C(2), INT64_C(0), 17)"
    );
    let mut code = String::new();
    emit_control_stmt(
        &mut code,
        "",
        &PirStmt::Assert {
            cond: PirExpr::Bool(false),
            message: PirExpr::Text("bad".into()),
            line: 12,
        },
    );
    assert!(code.contains("if (!(false)) prpl_fault("));
    assert!(code.contains("\"bad\", 12);"));
    code.clear();
    emit_control_stmt(&mut code, "", &PirStmt::Exit(None));
    assert_eq!(code, "exit(0);\n");
}

#[test]
fn record_and_list_access_preserve_custom_prefix_and_checked_index() {
    let field = PirExpr::Field {
        base: "row".into(),
        record_name: "Row".into(),
        field: "items".into(),
        ty: Ty::List(Box::new(Ty::Int)),
    };
    assert_eq!(emit_expr_with_prefix(&field, "local_"), "local_row.items");
    let indexed = PirExpr::Index {
        line: 1,
        base: Box::new(field),
        index: Box::new(PirExpr::Var("i".into(), Ty::Int)),
        ty: Ty::Int,
    };
    assert_eq!(
        emit_expr_with_prefix(&indexed, "local_"),
        "local_row.items.items[prpl_check_idx(local_i, local_row.items.len, 1)]"
    );
    let nested = PirExpr::FieldExpr {
        line: 1,
        base: Box::new(PirExpr::Var("data".into(), Ty::Text)),
        field: "count".into(),
        ty: Ty::Int,
    };
    assert_eq!(
        emit_expr_with_prefix(&nested, "local_"),
        "(local_data).count"
    );
    assert_eq!(
        emit_expr_with_prefix(&PirExpr::ListLen("rows".into()), "local_"),
        "local_rows.len"
    );
}
