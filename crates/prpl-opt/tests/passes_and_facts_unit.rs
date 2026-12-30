//! Table-driven unit tests for `passes`, `facts`, and `value_facts` in `prpl-opt`.

use prpl_check::{Ty, check_program};
use prpl_opt::{
    EffectClass, ExternalCalleeFact, ExternalSummaries, IntRange, ModuleFacts, OwnershipKind,
    PassReport, RANGE_WIDENING_THRESHOLD, classify_builtin, classify_builtin_explicit,
    compute_value_facts, load_hypergraph_summaries, run_egraph_pass, run_licm, run_pure_cse,
};
use prpl_pir::{PirExpr, PirModule, PirStmt, lower_program};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use prpl_syntax::parse;
use std::collections::BTreeSet;
use std::path::Path;

fn lower(src: &str) -> PirModule {
    let parsed = parse(src, "pf_unit.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "pf_unit.prpl");
    lower_program(&parsed.program, &checked)
}

fn pure_call(callee: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::Call {
        callee: callee.into(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    }
}

fn let_stmt(name: &str, ty: Ty, value: PirExpr) -> PirStmt {
    PirStmt::Let {
        name: name.into(),
        ty,
        value,
        input: None,
        array: None,
    }
}

#[test]
fn pure_cse_reuses_invalidates_and_respects_boundaries() {
    let pir = lower(
        "fn sq(x: int): int { return x * x }\nfn impure(x: int): int { print(x)\n return x }\n",
    );
    let facts = ModuleFacts::analyze(&pir);
    let call_x = pure_call("sq", vec![PirExpr::Var("x".into(), Ty::Int)]);
    let call_lit = pure_call("sq", vec![PirExpr::Bool(true), PirExpr::Text("a".into())]);
    let alloc_call = pure_call("fill", vec![PirExpr::Int(4), PirExpr::Int(0)]);
    let mut stmts = vec![
        let_stmt("a", Ty::Int, call_x.clone()),
        let_stmt("b", Ty::Int, call_x.clone()),
        let_stmt("arr", Ty::List(Box::new(Ty::Int)), alloc_call),
        PirStmt::Assign {
            name: "x".into(),
            op: AssignOp::Set,
            value: call_x.clone(),
            ty: Ty::Int,
            line: 1,
        },
        let_stmt("c", Ty::Int, call_x.clone()),
        PirStmt::AssignTarget {
            target: PirExpr::Index {
                base: Box::new(PirExpr::Var("arr".into(), Ty::List(Box::new(Ty::Int)))),
                index: Box::new(PirExpr::Int(0)),
                ty: Ty::Int,
                line: 1,
            },
            op: AssignOp::Set,
            value: call_x,
            contract: None,
            guard: None,
            line: 1,
        },
        let_stmt("imp", Ty::Int, pure_call("impure", vec![PirExpr::Int(1)])),
        let_stmt("d", Ty::Int, call_lit.clone()),
        PirStmt::Return(Some(call_lit)),
    ];
    let mut report = PassReport::default();
    run_pure_cse(&mut stmts, &facts, &mut report);
    assert_eq!(report.pure_calls_reused, 3);
    assert!(matches!(&stmts[1], PirStmt::Let { value: PirExpr::Var(v, _), .. } if v == "a"));
    assert!(matches!(
        &stmts[4],
        PirStmt::Let {
            value: PirExpr::Call { .. },
            ..
        }
    ));
    assert!(matches!(&stmts[8], PirStmt::Return(Some(PirExpr::Var(v, _))) if v == "d"));
}

#[test]
fn pure_cse_skips_self_referential_bindings() {
    let pir = lower("fn sq(x: int): int { return x * x }\n");
    let facts = ModuleFacts::analyze(&pir);
    let call_y = pure_call("sq", vec![PirExpr::Var("y".into(), Ty::Int)]);
    let mut self_ref = vec![
        let_stmt("y", Ty::Int, call_y.clone()),
        let_stmt("z", Ty::Int, call_y),
    ];
    let mut report = PassReport::default();
    run_pure_cse(&mut self_ref, &facts, &mut report);
    assert_eq!(report.pure_calls_reused, 0);
}

#[test]
fn licm_hoists_invariants_guards_inclusive_and_stops_at_barriers() {
    let pir = lower("fn sq(x: int): int { return x * x }\n");
    let facts = ModuleFacts::analyze(&pir);
    let risky = PirExpr::Binary {
        op: BinOp::Div,
        left: Box::new(PirExpr::Int(10)),
        right: Box::new(PirExpr::Var("i".into(), Ty::Int)),
        ty: Ty::Int,
        line: 1,
    };
    let mut stmts = vec![PirStmt::ForRange {
        var: "i".into(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(10),
        inclusive: true,
        body: vec![
            let_stmt("inv", Ty::Int, pure_call("sq", vec![PirExpr::Int(3)])),
            let_stmt("risky", Ty::Int, risky),
            let_stmt(
                "after_barrier",
                Ty::Int,
                pure_call("sq", vec![PirExpr::Int(4)]),
            ),
        ],
    }];
    let mut report = PassReport::default();
    run_licm(&mut stmts, &facts, &mut report);
    assert_eq!(report.invariants_hoisted, 1);
    let PirStmt::If {
        cond: PirExpr::Binary { op: BinOp::Le, .. },
        then_body,
        ..
    } = &stmts[0]
    else {
        panic!("expected <= guarded LICM if, got {:?}", stmts[0]);
    };
    assert_eq!(then_body.len(), 2);
}

#[test]
fn egraph_pass_rewrites_across_control_flow() {
    let zero_add = PirExpr::Binary {
        op: BinOp::Add,
        left: Box::new(PirExpr::Var("x".into(), Ty::Int)),
        right: Box::new(PirExpr::Int(0)),
        ty: Ty::Int,
        line: 1,
    };
    let mut eg_stmts = vec![
        PirStmt::If {
            cond: PirExpr::Bool(true),
            then_body: vec![PirStmt::Assign {
                name: "x".into(),
                op: AssignOp::Set,
                value: zero_add.clone(),
                ty: Ty::Int,
                line: 1,
            }],
            else_body: vec![PirStmt::Return(Some(zero_add.clone()))],
        },
        PirStmt::ForRange {
            var: "i".into(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(2),
            inclusive: false,
            body: vec![PirStmt::Expr(zero_add)],
        },
    ];
    let mut eg_rep = PassReport::default();
    run_egraph_pass(&mut eg_stmts, &mut eg_rep);
    assert_eq!(eg_rep.egraph_rewrites, 3);
}

#[test]
fn facts_classifies_builtins_and_handles_missing_hypergraph() {
    let builtin_cases = [
        ("abs", Some(EffectClass::Pure)),
        ("now_ms", Some(EffectClass::ReadOnly)),
        ("print", Some(EffectClass::Impure)),
        ("time.now", Some(EffectClass::ReadOnly)),
        ("time.sleep_ms", Some(EffectClass::Impure)),
        ("time.parse", Some(EffectClass::Pure)),
        ("board.get", Some(EffectClass::ReadOnly)),
        ("board.set", Some(EffectClass::Impure)),
        ("crypto.sha256", Some(EffectClass::Pure)),
        ("crypto.random_bytes", Some(EffectClass::Impure)),
        ("iso.uuid_v4", Some(EffectClass::Impure)),
        ("pqc.ml_kem_768_keygen", Some(EffectClass::Impure)),
        ("ui.term_width", Some(EffectClass::Impure)),
        ("fs.read", Some(EffectClass::Impure)),
        ("unknown.op", None),
    ];
    for (name, expected) in builtin_cases {
        assert_eq!(classify_builtin_explicit(name), expected, "{name}");
        assert_eq!(
            classify_builtin(name),
            expected.unwrap_or(EffectClass::Impure),
            "{name}"
        );
    }
    assert!(load_hypergraph_summaries(Path::new("/nonexistent/prpl_hg.sqlite")).is_empty());
}

#[test]
fn facts_external_summaries_affected_set_and_annotations() {
    let mut pir = lower(concat!(
        "fn leaf(x: int): int { return x + 1 }\n",
        "fn mid(a: int, b: int): int { return leaf(a) + b }\n",
        "fn top(n: int): int { let mut s = 0\n for i in 0..n { s += mid(i, 1) }\n return s }\n",
        "fn cold_err(n: int) { exit(n) }\n",
        "fn unrelated(k: int): int { return k }\n",
    ));
    let mut ext = ExternalSummaries::new();
    ext.insert(
        "ext_pure".into(),
        ExternalCalleeFact {
            effect: EffectClass::Pure,
            readonly_params: vec![true],
        },
    );
    ext.insert(
        "ext_impure".into(),
        ExternalCalleeFact {
            effect: EffectClass::Impure,
            readonly_params: vec![false],
        },
    );
    let facts = ModuleFacts::analyze_with_external(&pir, &ext);
    assert!(facts.is_callee_pure("leaf") && facts.is_callee_pure("ext_pure"));
    assert!(!facts.is_callee_pure("ext_impure"));
    assert!(facts.is_param_readonly("ext_pure", 0));
    assert!(!facts.is_param_readonly("ext_impure", 0) && !facts.is_param_readonly("missing", 0));
    assert!(facts.functions["mid"].is_auto_hot && !facts.functions["mid"].is_auto_cold);
    assert!(facts.functions["cold_err"].is_auto_cold);

    let affected = facts.affected_by_change(&["leaf"]);
    assert_eq!(
        affected,
        BTreeSet::from(["leaf".into(), "mid".into(), "top".into()])
    );
    assert!(!affected.contains("unrelated"));

    facts.annotate(&mut pir);
    let mid_fn = pir.functions.iter().find(|f| f.name == "mid").unwrap();
    assert!(
        mid_fn.markers.inferred_pure
            && mid_fn.markers.inferred_hot
            && !mid_fn.markers.inferred_cold
    );
}

#[test]
fn int_range_arithmetic_and_widening_boundaries() {
    assert_eq!(IntRange::interval(5, 2), IntRange::TOP);
    let r1 = IntRange::interval(-3, 4);
    let r2 = IntRange::interval(2, 5);
    assert_eq!(
        IntRange::eval_unary(UnaryOp::Neg, r1),
        IntRange::interval(-4, 3)
    );
    assert_eq!(
        IntRange::eval_unary(UnaryOp::Neg, IntRange::constant(i64::MIN)),
        IntRange::TOP
    );
    assert_eq!(IntRange::eval_unary(UnaryOp::Not, r1), IntRange::TOP);
    assert_eq!(
        IntRange::eval_binary(BinOp::Add, r1, r2),
        IntRange::interval(-1, 9)
    );
    assert_eq!(
        IntRange::eval_binary(BinOp::Sub, r1, r2),
        IntRange::interval(-8, 2)
    );
    assert_eq!(
        IntRange::eval_binary(BinOp::Mul, r1, r2),
        IntRange::interval(-15, 20)
    );
    assert_eq!(
        IntRange::eval_binary(
            BinOp::Mul,
            IntRange::constant(i64::MAX),
            IntRange::constant(2)
        ),
        IntRange::TOP
    );
    assert_eq!(IntRange::eval_binary(BinOp::Div, r1, r2), IntRange::TOP);

    let prev = IntRange::interval(0, 5);
    let next = IntRange::interval(0, 6);
    assert_eq!(
        IntRange::widen(
            prev,
            next,
            RANGE_WIDENING_THRESHOLD - 1,
            RANGE_WIDENING_THRESHOLD
        ),
        IntRange::interval(0, 6)
    );
    assert_eq!(
        IntRange::widen(
            prev,
            next,
            RANGE_WIDENING_THRESHOLD,
            RANGE_WIDENING_THRESHOLD
        ),
        IntRange {
            min: Some(0),
            max: None
        }
    );
    assert_eq!(
        IntRange::widen(
            IntRange::interval(0, 5),
            IntRange::interval(-1, 5),
            RANGE_WIDENING_THRESHOLD,
            RANGE_WIDENING_THRESHOLD
        ),
        IntRange {
            min: None,
            max: Some(5)
        }
    );
}

#[test]
fn value_facts_tracks_scc_ranges_ownership_and_proof_deps() {
    let pir = lower(concat!(
        "fn rec_a(n: int): int {\n",
        "  if n <= 0 { return 1 }\n",
        "  return rec_b(n - 1) + 1\n",
        "}\n",
        "fn rec_b(n: int): int {\n",
        "  if n <= 0 { return 2 }\n",
        "  return rec_a(n - 1) + 1\n",
        "}\n",
        "fn inspect(ro: int, esc: int): int {\n",
        "  let mut acc = 10\n",
        "  acc = 20\n",
        "  for i in 0..5 {\n",
        "    let tmp = ro + i\n",
        "  }\n",
        "  return esc\n",
        "}\n",
    ));
    let facts = ModuleFacts::analyze(&pir);
    assert!(facts.functions["rec_a"].is_recursive);
    assert_eq!(
        facts.functions["rec_a"].return_range,
        Some(IntRange {
            min: Some(1),
            max: None
        })
    );

    let inspect_fn = pir.functions.iter().find(|f| f.name == "inspect").unwrap();
    let vf = compute_value_facts(inspect_fn, &facts);
    assert_eq!(vf.values["ro"].ownership, OwnershipKind::BorrowedReadOnly);
    assert_eq!(vf.values["esc"].ownership, OwnershipKind::SharedEscaped);
    assert_eq!(vf.values["acc"].ownership, OwnershipKind::OwnedUnique);
    assert_eq!(vf.values["acc"].range, IntRange::interval(10, 20));
    assert_eq!(vf.values["i"].range, IntRange::interval(0, 5));
    assert!(
        vf.values["tmp"].proof_deps.contains("ro") && vf.values["tmp"].proof_deps.contains("i")
    );
}
