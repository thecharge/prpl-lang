use super::*;
use prpl_syntax::ast::AssignOp;
use prpl_types::Ty;

#[test]
fn body_writes_index_and_passes_mut_detect_target_mutations() {
    let write_xs = vec![PirStmt::AssignTarget {
        target: PirExpr::Index {
            base: Box::new(PirExpr::Var("xs".into(), Ty::Unknown)),
            index: Box::new(PirExpr::Int(0)),
            ty: Ty::Int,
            line: 1,
        },
        op: AssignOp::Set,
        value: PirExpr::Int(1),
        guard: None,
        contract: None,
        line: 1,
    }];
    assert!(body_writes_index(&write_xs, "xs"));
    assert!(!body_writes_index(&write_xs, "ys"));
    assert!(!body_writes_index(&[], "xs"));

    let mut sigs = BTreeMap::new();
    sigs.insert(
        "mutate_first".to_owned(),
        UnboxedSig {
            params: vec![("a".into(), UTy::IntList), ("b".into(), UTy::IntList)],
            mut_params: vec![true, false],
            ret: UTy::Int,
            allocates_locals: false,
        },
    );
    let call_stmt = vec![PirStmt::Expr(PirExpr::Call {
        callee: "mutate_first".into(),
        args: vec![
            PirExpr::Var("xs".into(), Ty::Unknown),
            PirExpr::Var("ys".into(), Ty::Unknown),
        ],
        ret_ty: Ty::Int,
        line: 1,
    })];
    assert!(body_passes_mut(&call_stmt, "xs", &sigs));
    assert!(!body_passes_mut(&call_stmt, "ys", &sigs));
    assert!(!body_passes_mut(&call_stmt, "xs", &BTreeMap::new()));
}
