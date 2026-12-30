//! Round-2 targeted mutation-killing unit tests for `prpl-opt`.
//! Covers remaining edge cases in `pco`, `stream_fusion`, `storage_reuse`,
//! `facts`, `passes`, `value_facts`, and `regions`.

use prpl_check::{Ty, check_program};
use prpl_opt::{
    IntRange, ModuleFacts, OptKind, OptReport, PassReport, PcoLedger, RewindKind,
    analyze_loop_region, certify_module, compute_value_facts, lower_pure_stream_fusion,
    lower_storage_reuse, proved_unique_buffers, run_licm, run_pure_cse,
};
use prpl_pir::{PirExpr, PirModule, PirRecordField, PirStmt, lower_program};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use prpl_syntax::parse;
use std::collections::BTreeSet;

fn lower(src: &str) -> PirModule {
    let parsed = parse(src, "r2.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "r2.prpl");
    lower_program(&parsed.program, &checked)
}

fn var_i(name: &str) -> PirExpr {
    PirExpr::Var(name.into(), Ty::Int)
}

fn list_ty() -> Ty {
    Ty::List(Box::new(Ty::Int))
}

fn idx_expr(arr: &str, idx: &str) -> PirExpr {
    PirExpr::Index {
        base: Box::new(PirExpr::Var(arr.into(), list_ty())),
        index: Box::new(var_i(idx)),
        ty: Ty::Int,
        line: 1,
    }
}

fn call_expr(callee: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::Call {
        callee: callee.into(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    }
}

#[test]
fn pco_certifies_nested_bounds_and_for_expr_streams() {
    let mut pir = lower("fn impure(x: int): int { print(x)\n return x }\n");
    let nested = PirStmt::ForRange {
        var: "i".into(),
        start: PirExpr::Int(0),
        end: PirExpr::ListLen("xs".into()),
        inclusive: false,
        body: vec![
            PirStmt::Expr(idx_expr("xs", "i")),
            PirStmt::While {
                cond: PirExpr::Bool(false),
                body: vec![PirStmt::Expr(idx_expr("xs", "i"))],
            },
        ],
    };
    let pure_comp = PirExpr::ForExpr(
        Box::new(PirStmt::ForRange {
            var: "k".into(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(3),
            inclusive: false,
            body: vec![PirStmt::Yield(var_i("k"))],
        }),
        1,
    );
    let impure_comp = PirExpr::ForExpr(
        Box::new(PirStmt::ForRange {
            var: "k".into(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(3),
            inclusive: false,
            body: vec![PirStmt::Expr(call_expr("impure", vec![var_i("k")]))],
        }),
        1,
    );
    let impure_method = PirExpr::MethodCall {
        receiver: Box::new(call_expr("impure", vec![PirExpr::Int(1)])),
        method: "map".into(),
        args: vec![PirExpr::Int(0)],
        ret_ty: list_ty(),
        line: 1,
    };
    pir.main_stmts = vec![
        nested,
        PirStmt::Expr(pure_comp),
        PirStmt::Expr(impure_comp),
        PirStmt::Expr(impure_method),
    ];
    let ledger = certify_module(&pir);
    let proved_bounds = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::BoundsCheckElision && c.selected)
        .count();
    assert_eq!(proved_bounds, 2);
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
}

#[test]
fn pco_certifies_foreach_capfor_memlimit_if_defer_and_exit() {
    let mut pir = lower("fn f() {}\n");
    pir.main_stmts = vec![
        PirStmt::ForEach {
            pat_names: vec!["e".into()],
            iter: PirExpr::Var("xs".into(), list_ty()),
            cap: None,
            body: vec![PirStmt::Expr(idx_expr("xs", "e"))],
        },
        PirStmt::CapFor {
            var: "c".into(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(2),
            inclusive: false,
            cap: 2,
            body: vec![PirStmt::Expr(idx_expr("xs", "c"))],
        },
        PirStmt::MemLimit {
            limit_bytes: 1024,
            body: vec![PirStmt::Expr(idx_expr("xs", "k"))],
        },
        PirStmt::If {
            cond: PirExpr::Bool(true),
            then_body: vec![PirStmt::Defer(idx_expr("xs", "k"))],
            else_body: vec![PirStmt::Exit(Some(idx_expr("xs", "k")))],
        },
    ];
    let ledger = certify_module(&pir);
    let fallback_bounds = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::BoundsCheckElision && !c.selected)
        .count();
    assert_eq!(fallback_bounds, 5);
}

#[test]
fn stream_fusion_boundaries_recursion_and_non_lambda_rejections() {
    let mut pir = lower("fn f(xs: int[]): int { return 0 }\n");
    let src = PirExpr::Var("xs".into(), list_ty());
    let take_call = |a: PirExpr, n: PirExpr| PirExpr::Call {
        callee: "take".into(),
        args: vec![a, n],
        ret_ty: list_ty(),
        line: 1,
    };
    let take_zero = take_call(take_call(src.clone(), PirExpr::Int(0)), PirExpr::Int(5));
    let take_rev = take_call(take_call(src.clone(), PirExpr::Int(2)), PirExpr::Int(9));
    let take_neg2 = take_call(take_call(src.clone(), PirExpr::Int(5)), PirExpr::Int(-1));
    let non_lambda_chain = PirExpr::MethodCall {
        receiver: Box::new(PirExpr::MethodCall {
            receiver: Box::new(src.clone()),
            method: "map".into(),
            args: vec![PirExpr::Int(1)],
            ret_ty: list_ty(),
            line: 1,
        }),
        method: "map".into(),
        args: vec![PirExpr::Int(2)],
        ret_ty: list_ty(),
        line: 1,
    };
    pir.functions[0].body = vec![
        PirStmt::If {
            cond: PirExpr::Bool(true),
            then_body: vec![PirStmt::Expr(take_zero)],
            else_body: vec![PirStmt::Expr(take_rev)],
        },
        PirStmt::ForRange {
            var: "i".into(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(1),
            inclusive: false,
            body: vec![PirStmt::Expr(take_neg2), PirStmt::Expr(non_lambda_chain)],
        },
        PirStmt::Return(Some(PirExpr::Int(0))),
    ];
    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    lower_pure_stream_fusion(&mut pir, &mut ledger, &mut report);
    assert_eq!(report.streams_fused, 2);
    assert!(ledger.certificates.iter().all(|c| !c.site.is_empty()));
    let PirStmt::If {
        then_body,
        else_body,
        ..
    } = &pir.functions[0].body[0]
    else {
        panic!("expected If");
    };
    assert!(matches!(
        &then_body[0],
        PirStmt::Expr(PirExpr::Call { args, .. }) if matches!(args.get(1), Some(PirExpr::Int(0)))
    ));
    assert!(matches!(
        &else_body[0],
        PirStmt::Expr(PirExpr::Call { args, .. }) if matches!(args.get(1), Some(PirExpr::Int(2)))
    ));
}

#[test]
fn storage_reuse_respects_limits_user_fill_and_all_alias_forms() {
    let lt = list_ty();
    let mk_assign = |name: &str, value: PirExpr| PirStmt::Assign {
        name: name.into(),
        op: AssignOp::Set,
        value,
        ty: lt.clone(),
        line: 1,
    };
    let lit_n = |n: usize| PirExpr::List {
        items: (0..n)
            .map(|i| (false, PirExpr::Int(i64::try_from(i).unwrap())))
            .collect(),
        elem_ty: Ty::Int,
    };
    let mut pir = lower("fn f() {}\n");
    pir.functions[0].body = vec![
        mk_assign("ok32", lit_n(32)),
        mk_assign("too33", lit_n(33)),
        mk_assign("empty", lit_n(0)),
        mk_assign(
            "spread",
            PirExpr::List {
                items: vec![(true, var_i("x"))],
                elem_ty: Ty::Int,
            },
        ),
        // Aliasing via Assign, Return, Yield, Lambda, List, RecordLit
        PirStmt::Assign {
            name: "other".into(),
            op: AssignOp::Set,
            value: PirExpr::Var("a_asn".into(), lt.clone()),
            ty: lt.clone(),
            line: 1,
        },
        mk_assign("a_asn", lit_n(1)),
        PirStmt::Return(Some(PirExpr::Var("a_ret".into(), lt.clone()))),
        mk_assign("a_ret", lit_n(1)),
        PirStmt::Yield(PirExpr::Var("a_yld".into(), lt.clone())),
        mk_assign("a_yld", lit_n(1)),
        PirStmt::Expr(PirExpr::Lambda {
            params: vec![],
            body: vec![PirStmt::Expr(PirExpr::Var("a_lam".into(), lt.clone()))],
            ret_ty: Ty::Void,
        }),
        mk_assign("a_lam", lit_n(1)),
        PirStmt::Expr(PirExpr::RecordLit {
            fields: vec![PirRecordField::Field {
                name: "k".into(),
                value: PirExpr::Var("a_rec".into(), lt.clone()),
            }],
            ty: Ty::Record("R".into()),
        }),
        mk_assign("a_rec", lit_n(1)),
    ];
    let unique = proved_unique_buffers(&pir.functions[0].body);
    assert!(unique.contains("ok32"));
    for aliased in ["a_asn", "a_ret", "a_yld", "a_lam", "a_rec"] {
        assert!(!unique.contains(aliased), "{aliased} should be aliased");
    }

    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    lower_storage_reuse(&mut pir, &mut ledger, &mut report);
    assert_eq!(report.storage_reuses, 4);
    assert!(matches!(&pir.functions[0].body[32], PirStmt::If { .. }));

    // User-defined `fill` prevents fill rewrite even though certified.
    let mut user_fill = lower("fn fill(n: int, v: int): int[] { return [v] }\n");
    user_fill.main_stmts = vec![mk_assign(
        "b",
        PirExpr::Call {
            callee: "fill".into(),
            args: vec![PirExpr::Int(2), PirExpr::Int(0)],
            ret_ty: lt.clone(),
            line: 1,
        },
    )];
    let mut l2 = PcoLedger::new();
    let mut r2 = OptReport::default();
    lower_storage_reuse(&mut user_fill, &mut l2, &mut r2);
    assert!(matches!(user_fill.main_stmts[0], PirStmt::Assign { .. }));
}

#[test]
fn facts_scc_affected_and_readonly_param_escape_matrix() {
    let pir = lower(concat!(
        "fn rec_a(n: int): int { if n <= 0 { return 0 }\n return rec_b(n - 1) }\n",
        "fn rec_b(n: int): int { if n <= 0 { return 0 }\n return rec_a(n - 1) }\n",
        "fn ro_fn(x: int): int { let y = abs(x)\n return y }\n",
        "fn mut_assign(x: int): int { let mut z = 1\n x = 2\n return z }\n",
        "fn list_esc(x: int): int[] { return [x] }\n",
        "fn if_esc(flag: bool, x: int): int { if flag { return x } else { return 0 } }\n",
        "fn loop_esc(n: int, x: int): int { for i in 0..n { return x }\n return 0 }\n",
    ));
    let facts = ModuleFacts::analyze(&pir);
    let affected = facts.affected_by_change(&["rec_a"]);
    assert_eq!(affected, BTreeSet::from(["rec_a".into(), "rec_b".into()]));

    assert!(facts.is_param_readonly("ro_fn", 0));
    assert!(!facts.is_param_readonly("mut_assign", 0));
    assert!(!facts.is_param_readonly("list_esc", 0));
    assert!(facts.is_param_readonly("if_esc", 0));
    assert!(!facts.is_param_readonly("if_esc", 1));
    assert!(facts.is_param_readonly("loop_esc", 0));
    assert!(!facts.is_param_readonly("loop_esc", 1));
}

#[test]
fn passes_cse_unknown_target_and_licm_control_barriers() {
    let pir = lower("fn sq(x: int): int { return x * x }\n");
    let facts = ModuleFacts::analyze(&pir);
    let sq1 = call_expr("sq", vec![PirExpr::Int(1)]);
    let mut cse_stmts = vec![
        PirStmt::Let {
            name: "a".into(),
            ty: Ty::Int,
            value: sq1.clone(),
            input: None,
            array: None,
        },
        // AssignTarget with non-var root clears cache.
        PirStmt::AssignTarget {
            target: PirExpr::Int(0),
            op: AssignOp::Set,
            value: PirExpr::Int(1),
            contract: None,
            guard: None,
            line: 1,
        },
        PirStmt::Let {
            name: "b".into(),
            ty: Ty::Int,
            value: sq1.clone(),
            input: None,
            array: None,
        },
    ];
    let mut r = PassReport::default();
    run_pure_cse(&mut cse_stmts, &facts, &mut r);
    assert_eq!(r.pure_calls_reused, 0);

    // LICM: Skip inside If else_body blocks later hoist.
    let mut licm_stmts = vec![PirStmt::ForRange {
        var: "i".into(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(5),
        inclusive: false,
        body: vec![
            PirStmt::If {
                cond: PirExpr::Bool(true),
                then_body: vec![],
                else_body: vec![PirStmt::Skip],
            },
            PirStmt::Let {
                name: "late".into(),
                ty: Ty::Int,
                value: sq1,
                input: None,
                array: None,
            },
        ],
    }];
    let mut r2 = PassReport::default();
    run_licm(&mut licm_stmts, &facts, &mut r2);
    assert_eq!(r2.invariants_hoisted, 0);
}

#[test]
fn value_facts_mul_range_else_loop_returns_and_regions_guards() {
    // Positive mul_range distinguishes checked_mul from checked_div.
    assert_eq!(
        IntRange::eval_binary(
            BinOp::Mul,
            IntRange::interval(2, 3),
            IntRange::interval(4, 5)
        ),
        IntRange::interval(8, 15)
    );
    // Partial overflow (only max*max overflows) must still yield TOP.
    assert_eq!(
        IntRange::eval_binary(
            BinOp::Mul,
            IntRange::interval(1, i64::MAX),
            IntRange::interval(1, 2)
        ),
        IntRange::TOP
    );

    let pir = lower(concat!(
        "fn branch_ret(b: bool): int {\n",
        "  if b { let x = 1 } else { return 7 }\n",
        "  for i in 0..3 { return 9 }\n",
        "  return 5\n",
        "}\n",
        "fn assign_chain(x: int): int {\n",
        "  let mut a = 2\n",
        "  a = x + 3\n",
        "  let b = a + 1\n",
        "  return b\n",
        "}\n",
    ));
    let facts = ModuleFacts::analyze(&pir);
    assert_eq!(
        facts.functions["branch_ret"].return_range,
        Some(IntRange::interval(5, 9))
    );
    let vf = compute_value_facts(&pir.functions[1], &facts);
    assert!(vf.values["a"].proof_deps.contains("x"));
    assert_eq!(vf.values["b"].range, IntRange::TOP);

    // Regions: IndirectCall escapes, and non-matching push base does NOT mark growing_lists.
    let indirect = vec![PirStmt::Expr(PirExpr::IndirectCall {
        callee: Box::new(var_i("cb")),
        args: vec![],
        ret_ty: Ty::Int,
    })];
    let p_ind = analyze_loop_region(&pir, &indirect);
    assert_eq!(p_ind.rewind_kind, RewindKind::None);
    assert!(p_ind.escapes);

    let wrong_push = vec![PirStmt::Assign {
        name: "xs".into(),
        op: AssignOp::Set,
        value: PirExpr::MethodCall {
            receiver: Box::new(PirExpr::Var("other".into(), list_ty())),
            method: "push".into(),
            args: vec![PirExpr::Unary {
                op: UnaryOp::Neg,
                expr: Box::new(PirExpr::Int(1)),
                line: 1,
            }],
            ret_ty: list_ty(),
            line: 1,
        },
        ty: list_ty(),
        line: 1,
    }];
    let p_wp = analyze_loop_region(&pir, &wrong_push);
    assert!(p_wp.growing_lists.is_empty());
    assert!(p_wp.carried_bindings.contains_key("xs"));
}
