//! Table-driven unit tests for `stream_fusion` and `storage_reuse` in `prpl-opt`.

use prpl_check::{Ty, check_program};
use prpl_opt::{
    OptEvidence, OptKind, OptReport, PcoLedger, lower_pure_stream_fusion, lower_storage_reuse,
    proved_unique_buffers,
};
use prpl_pir::{PirExpr, PirModule, PirStmt, lower_program};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use prpl_syntax::parse;

fn lower(src: &str) -> PirModule {
    let parsed = parse(src, "sr_unit.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "sr_unit.prpl");
    lower_program(&parsed.program, &checked)
}

fn unary_lambda(param: &str, body: PirExpr) -> PirExpr {
    PirExpr::Lambda {
        params: vec![(param.into(), Ty::Int)],
        body: vec![PirStmt::Return(Some(body))],
        ret_ty: Ty::Int,
    }
}

fn binary_lambda(p1: &str, p2: &str, body: PirExpr) -> PirExpr {
    PirExpr::Lambda {
        params: vec![(p1.into(), Ty::Int), (p2.into(), Ty::Int)],
        body: vec![PirStmt::Return(Some(body))],
        ret_ty: Ty::Int,
    }
}

fn method_call(receiver: PirExpr, method: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::MethodCall {
        receiver: Box::new(receiver),
        method: method.into(),
        args,
        ret_ty: Ty::List(Box::new(Ty::Int)),
        line: 1,
    }
}

fn call_expr(callee: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::Call {
        callee: callee.into(),
        args,
        ret_ty: Ty::List(Box::new(Ty::Int)),
        line: 1,
    }
}

#[test]
fn stream_fusion_take_take_and_guards() {
    let mut pir = lower("fn impure(x: int): int { print(x)\n return x }\n");
    let src = PirExpr::Var("xs".into(), Ty::List(Box::new(Ty::Int)));
    let take_min = call_expr(
        "take",
        vec![
            call_expr("take", vec![src.clone(), PirExpr::Int(8)]),
            PirExpr::Int(3),
        ],
    );
    let take_neg = call_expr(
        "take",
        vec![
            call_expr("take", vec![src.clone(), PirExpr::Int(-1)]),
            PirExpr::Int(3),
        ],
    );
    let take_impure = call_expr(
        "take",
        vec![
            call_expr(
                "take",
                vec![call_expr("impure", vec![PirExpr::Int(1)]), PirExpr::Int(5)],
            ),
            PirExpr::Int(2),
        ],
    );
    pir.main_stmts = vec![
        PirStmt::Expr(take_min),
        PirStmt::Expr(take_neg),
        PirStmt::Expr(take_impure),
    ];

    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    lower_pure_stream_fusion(&mut pir, &mut ledger, &mut report);
    assert_eq!(report.streams_fused, 1);
    assert!(matches!(
        &pir.main_stmts[0],
        PirStmt::Expr(PirExpr::Call { callee, args, .. })
            if callee == "take" && matches!(args.as_slice(), [PirExpr::Var(n, _), PirExpr::Int(3)] if n == "xs")
    ));
    assert!(
        ledger
            .certificates
            .iter()
            .any(|c| c.kind == OptKind::PureStreamFusion && c.selected)
    );
    assert!(
        ledger
            .certificates
            .iter()
            .any(|c| c.kind == OptKind::PureStreamFusion && !c.selected)
    );

    // User-defined `take` disables take-take fusion.
    let mut shadowed = lower("fn take(x: int, n: int): int { return x + n }\n");
    shadowed.main_stmts = vec![PirStmt::Expr(call_expr(
        "take",
        vec![
            call_expr("take", vec![src, PirExpr::Int(5)]),
            PirExpr::Int(2),
        ],
    ))];
    let mut l2 = PcoLedger::new();
    let mut r2 = OptReport::default();
    lower_pure_stream_fusion(&mut shadowed, &mut l2, &mut r2);
    assert_eq!(r2.streams_fused, 0);
}

fn sample_lambdas() -> (PirExpr, PirExpr, PirExpr, PirExpr, PirExpr) {
    let x = PirExpr::Var("x".into(), Ty::Int);
    let a = PirExpr::Var("a".into(), Ty::Int);
    let inc = unary_lambda(
        "x",
        PirExpr::Binary {
            op: BinOp::Add,
            left: Box::new(x.clone()),
            right: Box::new(PirExpr::Int(1)),
            ty: Ty::Int,
            line: 1,
        },
    );
    let neg_x = unary_lambda(
        "x",
        PirExpr::Unary {
            op: UnaryOp::Neg,
            expr: Box::new(x.clone()),
            line: 1,
        },
    );
    let pos = unary_lambda(
        "x",
        PirExpr::Binary {
            op: BinOp::Gt,
            left: Box::new(x.clone()),
            right: Box::new(PirExpr::Int(0)),
            ty: Ty::Bool,
            line: 1,
        },
    );
    let sum = binary_lambda(
        "a",
        "x",
        PirExpr::Binary {
            op: BinOp::Add,
            left: Box::new(a),
            right: Box::new(x.clone()),
            ty: Ty::Int,
            line: 1,
        },
    );
    let bad = unary_lambda("x", call_expr("impure", vec![x]));
    (inc, neg_x, pos, sum, bad)
}

#[test]
fn stream_fusion_fuses_all_method_and_call_chain_pairs_and_rejects_impure() {
    let mut pir = lower("fn impure(x: int): int { print(x)\n return x }\n");
    let src = PirExpr::Var("xs".into(), Ty::List(Box::new(Ty::Int)));
    let (inc, neg_x, pos, sum, bad) = sample_lambdas();
    let mc = |r, m, a| PirStmt::Expr(method_call(r, m, a));
    let cc = |c, a| PirStmt::Expr(call_expr(c, a));

    pir.main_stmts = vec![
        mc(
            method_call(src.clone(), "map", vec![inc.clone()]),
            "map",
            vec![neg_x.clone()],
        ),
        mc(
            method_call(src.clone(), "filter", vec![pos.clone()]),
            "map",
            vec![inc.clone()],
        ),
        mc(
            method_call(src.clone(), "map", vec![inc.clone()]),
            "filter",
            vec![pos.clone()],
        ),
        mc(
            method_call(src.clone(), "filter", vec![pos.clone()]),
            "filter",
            vec![pos.clone()],
        ),
        mc(
            method_call(src.clone(), "map", vec![inc.clone()]),
            "reduce",
            vec![PirExpr::Int(0), sum.clone()],
        ),
        mc(
            method_call(src.clone(), "filter", vec![pos.clone()]),
            "reduce",
            vec![PirExpr::Int(0), sum],
        ),
        cc(
            "map",
            vec![call_expr("map", vec![src.clone(), inc.clone()]), neg_x],
        ),
        cc(
            "map",
            vec![
                call_expr("filter", vec![src.clone(), pos.clone()]),
                inc.clone(),
            ],
        ),
        cc(
            "filter",
            vec![
                call_expr("map", vec![src.clone(), inc.clone()]),
                pos.clone(),
            ],
        ),
        cc(
            "filter",
            vec![call_expr("filter", vec![src.clone(), pos.clone()]), pos],
        ),
        mc(method_call(src, "map", vec![bad]), "map", vec![inc]),
    ];

    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    lower_pure_stream_fusion(&mut pir, &mut ledger, &mut report);
    assert_eq!(report.streams_fused, 10);
    assert_eq!(ledger.selected_count(), 10);
    assert_eq!(ledger.fallback_count(), 1);
    assert!(matches!(
        pir.main_stmts[0],
        PirStmt::Expr(PirExpr::ForExpr(..))
    ));
    assert!(
        matches!(pir.main_stmts[4], PirStmt::Expr(PirExpr::MethodCall { ref method, .. }) if method == "reduce")
    );
    assert!(
        matches!(pir.main_stmts[10], PirStmt::Expr(PirExpr::MethodCall { ref method, .. }) if method == "map")
    );
}

fn assign_list(name: &str, list_ty: &Ty, value: PirExpr, line: usize) -> PirStmt {
    PirStmt::Assign {
        name: name.into(),
        op: AssignOp::Set,
        value,
        ty: list_ty.clone(),
        line,
    }
}

fn build_storage_reuse_stmts(list_ty: &Ty) -> Vec<PirStmt> {
    let lit = |n: i64| PirExpr::List {
        items: vec![(false, PirExpr::Int(n))],
        elem_ty: Ty::Int,
    };
    let fill_call = PirExpr::Call {
        callee: "fill".into(),
        args: vec![PirExpr::Int(4), PirExpr::Int(9)],
        ret_ty: list_ty.clone(),
        line: 1,
    };
    let self_idx = PirExpr::List {
        items: vec![(
            false,
            PirExpr::Index {
                base: Box::new(PirExpr::Var("self_ref".into(), list_ty.clone())),
                index: Box::new(PirExpr::Int(0)),
                ty: Ty::Int,
                line: 4,
            },
        )],
        elem_ty: Ty::Int,
    };
    vec![
        assign_list("u_fill", list_ty, fill_call, 1),
        assign_list(
            "u_lit",
            list_ty,
            PirExpr::List {
                items: vec![(false, PirExpr::Int(1)), (false, PirExpr::Int(2))],
                elem_ty: Ty::Unknown,
            },
            2,
        ),
        PirStmt::Let {
            name: "alias".into(),
            ty: list_ty.clone(),
            value: PirExpr::Var("a_let".into(), list_ty.clone()),
            input: None,
            array: None,
        },
        assign_list("a_let", list_ty, lit(3), 3),
        assign_list("self_ref", list_ty, self_idx, 4),
        PirStmt::Expr(call_expr(
            "sink",
            vec![PirExpr::Var("a_call".into(), list_ty.clone())],
        )),
        assign_list("a_call", list_ty, lit(5), 5),
        PirStmt::Expr(call_expr(
            "len",
            vec![PirExpr::Var("u_fill".into(), list_ty.clone())],
        )),
    ]
}

#[test]
fn storage_reuse_lowers_fill_and_list_literals_and_blocks_aliases() {
    let list_ty = Ty::List(Box::new(Ty::Int));
    let mut pir = lower("fn sink(xs: int[]) { print(len(xs)) }\n");
    pir.main_stmts = build_storage_reuse_stmts(&list_ty);

    let unique = proved_unique_buffers(&pir.main_stmts);
    assert!(unique.contains("u_fill") && unique.contains("u_lit"));
    assert!(
        !unique.contains("a_let") && !unique.contains("self_ref") && !unique.contains("a_call")
    );

    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    lower_storage_reuse(&mut pir, &mut ledger, &mut report);
    assert_eq!(report.storage_reuses, 2);
    assert_eq!((ledger.selected_count(), ledger.fallback_count()), (2, 3));
    assert!(
        ledger
            .certificates
            .iter()
            .all(|c| c.kind == OptKind::StorageReuse)
    );
    assert!(
        ledger
            .certificates
            .iter()
            .any(|c| c.evidence == OptEvidence::Proved && c.selected)
    );
    assert!(
        ledger
            .certificates
            .iter()
            .any(|c| c.evidence == OptEvidence::Unknown && !c.selected)
    );
}
