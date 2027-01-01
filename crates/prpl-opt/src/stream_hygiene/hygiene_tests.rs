//! Mutation-killing unit tests for `prpl_opt::stream_hygiene`.

use super::{HygieneError, collect_used_names, expr_has_free_var, hygienic_rename_expr};
use prpl_pir::{PirExpr, PirStmt};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use prpl_types::Ty;

fn var_i(name: &str) -> PirExpr {
    PirExpr::Var(name.to_string(), Ty::Int)
}

#[test]
fn collect_used_names_gathers_stmts_patterns_fields_and_lambdas() {
    let stmts = vec![
        PirStmt::Let {
            name: "a".to_string(),
            ty: Ty::Int,
            value: PirExpr::Field {
                base: "rec".to_string(),
                record_name: "R".to_string(),
                field: "f".to_string(),
                ty: Ty::Int,
            },
            input: None,
            array: None,
        },
        PirStmt::ForEach {
            pat_names: vec!["p1".to_string(), "p2".to_string()],
            iter: PirExpr::ListLen("arr".to_string()),
            cap: None,
            body: vec![PirStmt::Expr(PirExpr::Lambda {
                params: vec![("lp".to_string(), Ty::Int)],
                ret_ty: Ty::Int,
                body: vec![PirStmt::Return(Some(var_i("inner_v")))],
            })],
        },
    ];
    let used = collect_used_names(&[("param0".to_string(), Ty::Int)], &stmts);
    for expected in ["param0", "a", "rec", "p1", "p2", "arr", "lp", "inner_v"] {
        assert!(used.contains(expected), "missing {expected} in {used:?}");
    }
}

#[test]
fn free_var_finder_respects_lambda_and_let_shadowing() {
    // Lambda with two params `[("other", Int), ("x", Int)]` shadows `x` (kills swap-match `all`)
    let shadowed_lam = PirExpr::Lambda {
        params: vec![("other".to_string(), Ty::Int), ("x".to_string(), Ty::Int)],
        ret_ty: Ty::Int,
        body: vec![PirStmt::Return(Some(var_i("x")))],
    };
    assert!(!expr_has_free_var(&shadowed_lam, "x"));

    // Lambda not binding `x` exposes `x` free in body
    let free_lam = PirExpr::Lambda {
        params: vec![("y".to_string(), Ty::Int)],
        ret_ty: Ty::Int,
        body: vec![
            PirStmt::Expr(PirExpr::Int(1)),
            PirStmt::Return(Some(var_i("x"))),
        ],
    };
    assert!(expr_has_free_var(&free_lam, "x"));
    assert!(!expr_has_free_var(&free_lam, "z"));

    // Block where `let x = 1; return x` shadows `x` after Let, vs `return x; let x = 1`
    let shadowed_block = PirExpr::Lambda {
        params: vec![],
        ret_ty: Ty::Int,
        body: vec![
            PirStmt::Let {
                name: "x".to_string(),
                ty: Ty::Int,
                value: PirExpr::Int(1),
                input: None,
                array: None,
            },
            PirStmt::Return(Some(var_i("x"))),
        ],
    };
    assert!(!expr_has_free_var(&shadowed_block, "x"));
}

#[test]
fn hygienic_rename_handles_same_name_shadowing_collisions_and_recursion() {
    // Same-name rename is a no-op returning Ok
    let same = hygienic_rename_expr(&var_i("x"), "x", "x").expect("same name ok");
    assert_eq!(format!("{same:?}"), format!("{:?}", var_i("x")));

    // Lambda shadowing `from` does not rename body (kills swap-match `all`)
    let lam_shadow = PirExpr::Lambda {
        params: vec![("a".to_string(), Ty::Int), ("x".to_string(), Ty::Int)],
        ret_ty: Ty::Int,
        body: vec![PirStmt::Return(Some(var_i("x")))],
    };
    let r_shadow = hygienic_rename_expr(&lam_shadow, "x", "y").expect("shadow ok");
    assert!(format!("{r_shadow:?}").contains("\"x\""));

    // Lambda with param colliding with `to` -> BinderCollision
    let lam_collide = PirExpr::Lambda {
        params: vec![("a".to_string(), Ty::Int), ("y".to_string(), Ty::Int)],
        ret_ty: Ty::Int,
        body: vec![PirStmt::Return(Some(var_i("x")))],
    };
    assert_eq!(
        hygienic_rename_expr(&lam_collide, "x", "y").expect_err("lambda collision"),
        HygieneError::BinderCollision
    );

    // Assign to `from` -> MutatedBinder; Assign to `to` -> BinderCollision
    let assign_from = PirExpr::Lambda {
        params: vec![],
        ret_ty: Ty::Int,
        body: vec![PirStmt::Assign {
            name: "x".to_string(),
            ty: Ty::Int,
            op: AssignOp::Set,
            value: PirExpr::Int(1),
            line: 1,
        }],
    };
    assert_eq!(
        hygienic_rename_expr(&assign_from, "x", "y").expect_err("mutated from binder"),
        HygieneError::MutatedBinder
    );

    let assign_to = PirExpr::Lambda {
        params: vec![],
        ret_ty: Ty::Int,
        body: vec![PirStmt::Assign {
            name: "y".to_string(),
            ty: Ty::Int,
            op: AssignOp::Set,
            value: var_i("x"),
            line: 1,
        }],
    };
    assert_eq!(
        hygienic_rename_expr(&assign_to, "x", "y").expect_err("mutated to binder"),
        HygieneError::MutatedBinder
    );
}

#[test]
fn hygienic_rename_for_range_and_let_shadowing() {
    let for_collide = PirExpr::Lambda {
        params: vec![],
        ret_ty: Ty::Int,
        body: vec![PirStmt::ForRange {
            var: "y".to_string(),
            start: var_i("x"),
            end: PirExpr::Int(5),
            inclusive: false,
            body: vec![PirStmt::Expr(var_i("x"))],
        }],
    };
    assert_eq!(
        hygienic_rename_expr(&for_collide, "x", "y").expect_err("for-range collision"),
        HygieneError::BinderCollision
    );

    let for_shadow = PirExpr::Lambda {
        params: vec![],
        ret_ty: Ty::Int,
        body: vec![PirStmt::ForRange {
            var: "x".to_string(),
            start: var_i("x"),
            end: PirExpr::Int(5),
            inclusive: false,
            body: vec![PirStmt::Expr(var_i("x"))],
        }],
    };
    let r_for = hygienic_rename_expr(&for_shadow, "x", "y").expect("for shadow ok");
    let rendered = format!("{r_for:?}");
    assert!(rendered.contains("start: Var(\"y\""), "{rendered}");
    assert!(rendered.contains("Expr(Var(\"x\""), "{rendered}");

    // Let shadowing `from` stops renaming subsequent statements
    let let_shadow = PirExpr::Lambda {
        params: vec![],
        ret_ty: Ty::Int,
        body: vec![
            PirStmt::Let {
                name: "x".to_string(),
                ty: Ty::Int,
                value: var_i("x"),
                input: None,
                array: None,
            },
            PirStmt::Return(Some(var_i("x"))),
        ],
    };
    let r_let = hygienic_rename_expr(&let_shadow, "x", "y").expect("let shadow ok");
    let r_let_s = format!("{r_let:?}");
    assert!(r_let_s.contains("value: Var(\"y\""), "{r_let_s}");
    assert!(r_let_s.contains("Return(Some(Var(\"x\""), "{r_let_s}");
}

#[test]
fn hygienic_rename_propagates_errors_through_compound_exprs() {
    let bad = PirExpr::Lambda {
        params: vec![("y".to_string(), Ty::Int)],
        ret_ty: Ty::Int,
        body: vec![PirStmt::Return(Some(var_i("x")))],
    };
    for wrapped in [
        PirExpr::Unary {
            line: 1,
            op: UnaryOp::Neg,
            expr: Box::new(bad.clone()),
        },
        PirExpr::Binary {
            op: BinOp::Add,
            left: Box::new(bad.clone()),
            right: Box::new(PirExpr::Int(1)),
            ty: Ty::Int,
            line: 1,
        },
        PirExpr::Binary {
            op: BinOp::Add,
            left: Box::new(PirExpr::Int(1)),
            right: Box::new(bad.clone()),
            ty: Ty::Int,
            line: 1,
        },
        PirExpr::Call {
            callee: "f".to_string(),
            args: vec![bad.clone()],
            ret_ty: Ty::Int,
            line: 1,
        },
        PirExpr::MethodCall {
            receiver: Box::new(bad.clone()),
            method: "m".to_string(),
            args: vec![],
            ret_ty: Ty::Int,
            line: 1,
        },
        PirExpr::MethodCall {
            receiver: Box::new(PirExpr::Int(1)),
            method: "m".to_string(),
            args: vec![bad.clone()],
            ret_ty: Ty::Int,
            line: 1,
        },
        PirExpr::FieldExpr {
            base: Box::new(bad),
            field: "f".to_string(),
            ty: Ty::Int,
            line: 1,
        },
    ] {
        assert!(hygienic_rename_expr(&wrapped, "x", "y").is_err());
    }
}
