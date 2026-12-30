use super::*;
use prpl_check::{Ty, check_program};
use prpl_pir::lower_program;
use prpl_syntax::ast::AssignOp;
use prpl_syntax::parse;

#[test]
fn record_guard_handles_all_scalars_optional_and_untyped() {
    let src = "type Rec = { t: text, b?: bool, i: int, f: float }\ntype Bad = { xs: int[] }\n";
    let parsed = parse(src, "guard.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "guard.prpl");
    let c = record_guard(&checked.records["Rec"], "v");
    assert!(c.contains("v.tag == PV_REC"), "{c}");
    assert!(c.contains("== PV_TEXT"), "{c}");
    assert!(
        c.contains("== PV_NULL || pv_rec_get_field(v, \"b\").tag == PV_BOOL"),
        "{c}"
    );
    assert!(c.contains("== PV_INT"), "{c}");
    assert!(c.contains("== PV_FLOAT"), "{c}");
    assert_eq!(record_guard(&checked.records["Bad"], "v"), "pv_bool(false)");
}

#[test]
fn collect_lambda_refs_scratch_and_iterator_qualifier() {
    let stmts = vec![
        PirStmt::Assign {
            name: "acc".into(),
            op: AssignOp::Set,
            value: PirExpr::Field {
                base: "rec".into(),
                record_name: "Rec".into(),
                field: "x".into(),
                ty: Ty::Int,
            },
            ty: Ty::Int,
            line: 1,
        },
        PirStmt::Expr(PirExpr::ListLen("items".into())),
        PirStmt::ForRecordList {
            var: "r".into(),
            list_var: "rows".into(),
            record_name: "Rec".into(),
            body: vec![PirStmt::Expr(PirExpr::Call {
                callee: "helper".into(),
                args: vec![PirExpr::Var("arg".into(), Ty::Int)],
                ret_ty: Ty::Int,
                line: 1,
            })],
        },
    ];
    let refs = collect_lambda_refs(&stmts);
    for expected in ["acc", "rec", "items", "rows", "helper", "arg"] {
        assert!(refs.contains(expected), "missing {expected}");
    }

    let parsed = parse("let x = 1\n", "empty.prpl");
    let checked = check_program(&parsed.program, "empty.prpl");
    let empty_mod = lower_program(&parsed.program, &checked);
    assert!(!yield_body_has_scratch(
        &empty_mod,
        &[PirStmt::Expr(PirExpr::Int(1))]
    ));
    assert!(yield_body_has_scratch(
        &empty_mod,
        &[PirStmt::Forever { body: vec![] }]
    ));
    assert!(yield_body_has_scratch(
        &empty_mod,
        &[PirStmt::While {
            cond: PirExpr::Bool(false),
            body: vec![]
        }]
    ));
    assert_eq!(iterator_qualifier(&[PirStmt::Expr(PirExpr::Int(1))]), "");
    assert_eq!(
        iterator_qualifier(&[PirStmt::Defer(PirExpr::Int(1))]),
        "volatile "
    );
}
