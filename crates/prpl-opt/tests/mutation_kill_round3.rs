//! Round-3 surgical mutation-killing unit tests for `prpl-opt`.
//! Targets `pco` mutation/purity visitors & JSON formatting, `storage_reuse`
//! reasons & branches, `passes` CSE invalidation & LICM barriers, and
//! `value_facts` nested escaping & deps.

use prpl_check::{Ty, check_program};
use prpl_opt::{
    ModuleFacts, OptEvidence, OptKind, OptReport, OwnershipKind, PassReport, PcoLedger,
    certify_module, compute_value_facts, lower_storage_reuse, proved_unique_buffers, run_licm,
    run_pure_cse,
};
use prpl_pir::{PirExpr, PirModule, PirStmt, lower_program};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use prpl_syntax::parse;

fn lower(src: &str) -> PirModule {
    let parsed = parse(src, "r3.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "r3.prpl");
    lower_program(&parsed.program, &checked)
}

fn list_ty() -> Ty {
    Ty::List(Box::new(Ty::Int))
}

fn var_i(name: &str) -> PirExpr {
    PirExpr::Var(name.into(), Ty::Int)
}

fn var_l(name: &str) -> PirExpr {
    PirExpr::Var(name.into(), list_ty())
}

fn idx(arr: &str, i: &str) -> PirExpr {
    PirExpr::Index {
        base: Box::new(var_l(arr)),
        index: Box::new(var_i(i)),
        ty: Ty::Int,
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

fn let_i(name: &str, value: PirExpr) -> PirStmt {
    PirStmt::Let {
        name: name.into(),
        ty: Ty::Int,
        value,
        input: None,
        array: None,
    }
}

#[test]
fn pco_json_exact_formatting_and_scope_rewind_and_assign_target() {
    let empty = PcoLedger::new().to_json();
    assert!(empty.ends_with("\"certificates\": []\n}\n"), "{empty}");

    let mut one = PcoLedger::new();
    one.select_if_proved(OptKind::RegionRewind, "f", "s0", OptEvidence::Proved, "ok");
    let j1 = one.to_json();
    assert!(!j1.contains("},"), "{j1}");
    assert!(j1.ends_with("    }\n  ]\n}\n"), "{j1}");

    let mut pir = lower("fn f() {}\n");
    pir.main_stmts = vec![
        PirStmt::ForRange {
            var: "i".into(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(3),
            inclusive: false,
            body: vec![PirStmt::Defer(PirExpr::Int(1))],
        },
        PirStmt::AssignTarget {
            target: idx("xs", "k"),
            op: AssignOp::Set,
            value: idx("ys", "k"),
            contract: None,
            guard: None,
            line: 1,
        },
    ];
    let ledger = certify_module(&pir);
    assert!(ledger.certificates.iter().any(|c| {
        c.kind == OptKind::RegionRewind && c.selected && c.reason.contains("scope-rewindable")
    }));
    let bce_count = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::BoundsCheckElision && !c.selected)
        .count();
    assert_eq!(bce_count, 2);
}

#[test]
fn pco_bounds_rejects_mut_ref_call_mutating_method_and_index_write() {
    let src = concat!(
        "fn mut_arr(mut a: int[]) { a[0] = 1 }\n",
        "fn ro_arr(a: int[]): int { return len(a) }\n",
    );
    let len_xs = PirExpr::ListLen("xs".into());
    let mk_loop = |extra: PirStmt| PirStmt::ForRange {
        var: "i".into(),
        start: PirExpr::Int(0),
        end: len_xs.clone(),
        inclusive: false,
        body: vec![extra, PirStmt::Expr(idx("xs", "i"))],
    };
    let mk_method = |method: &str, args: Vec<PirExpr>| {
        PirStmt::Expr(PirExpr::MethodCall {
            receiver: Box::new(var_l("xs")),
            method: method.into(),
            args,
            ret_ty: Ty::Int,
            line: 1,
        })
    };
    let mk_assign_target = |target: PirExpr| PirStmt::AssignTarget {
        target,
        op: AssignOp::Set,
        value: PirExpr::Int(9),
        contract: None,
        guard: None,
        line: 1,
    };
    let field_target = PirExpr::Field {
        base: "xs".into(),
        record_name: "R".into(),
        field: "f".into(),
        ty: Ty::Int,
    };
    let cases: Vec<(&str, PirStmt, bool)> = vec![
        (
            "ro_call_ok",
            PirStmt::Expr(call("ro_arr", vec![var_l("xs")])),
            true,
        ),
        (
            "mut_call_blocks",
            PirStmt::Expr(call("mut_arr", vec![var_l("xs")])),
            false,
        ),
        (
            "push_method_blocks",
            mk_method("push", vec![PirExpr::Int(1)]),
            false,
        ),
        ("len_method_ok", mk_method("len", vec![]), true),
        (
            "assign_target_idx_blocks",
            mk_assign_target(idx("xs", "i")),
            false,
        ),
        (
            "assign_target_field_blocks",
            mk_assign_target(field_target),
            false,
        ),
    ];
    for (label, extra, expect_proved) in cases {
        let mut pir = lower(src);
        pir.main_stmts = vec![mk_loop(extra)];
        let ledger = certify_module(&pir);
        let any_proved = ledger
            .certificates
            .iter()
            .any(|c| c.kind == OptKind::BoundsCheckElision && c.selected);
        assert_eq!(any_proved, expect_proved, "{label}");
    }
}

#[test]
fn pco_stream_purity_rejects_impure_method_and_indirect_call() {
    let mut pir = lower("fn f() {}\n");
    let impure_method_arg = PirExpr::MethodCall {
        receiver: Box::new(var_l("xs")),
        method: "write".into(),
        args: vec![PirExpr::Int(1)],
        ret_ty: Ty::Void,
        line: 1,
    };
    let indirect_arg = PirExpr::IndirectCall {
        callee: Box::new(var_i("cb")),
        args: vec![],
        ret_ty: Ty::Int,
    };
    pir.main_stmts = vec![
        PirStmt::Expr(call("map", vec![var_l("xs"), impure_method_arg])),
        PirStmt::Expr(call("map", vec![var_l("xs"), indirect_arg])),
    ];
    let ledger = certify_module(&pir);
    let streams: Vec<_> = ledger
        .certificates
        .iter()
        .filter(|c| c.kind == OptKind::PureStreamFusion)
        .collect();
    assert_eq!(streams.len(), 2);
    assert!(streams.iter().all(|c| !c.selected));
}

#[test]
fn storage_reuse_if_branches_reasons_self_assign_and_non_buffer_guards() {
    let lt = list_ty();
    let lit = |n: i64| PirExpr::List {
        items: vec![(false, PirExpr::Int(n))],
        elem_ty: Ty::Int,
    };
    let assign_buf = |name: &str, value: PirExpr| PirStmt::Assign {
        name: name.into(),
        op: AssignOp::Set,
        value,
        ty: lt.clone(),
        line: 1,
    };
    let mut pir = lower("fn f() {}\n");
    pir.main_stmts = vec![
        // Self-assign `u_self = u_self` must NOT alias `u_self`.
        assign_buf("u_self", var_l("u_self")),
        PirStmt::If {
            cond: PirExpr::Bool(true),
            then_body: vec![assign_buf("u_self", lit(1))],
            else_body: vec![assign_buf("u_else", lit(2))],
        },
        // Captured inside a list literal -> aliased.
        PirStmt::Expr(PirExpr::List {
            items: vec![(false, var_l("a_item"))],
            elem_ty: lt.clone(),
        }),
        assign_buf("a_item", lit(3)),
        // Non-buffer type with fill call -> ignored.
        PirStmt::Assign {
            name: "scalar".into(),
            op: AssignOp::Set,
            value: call("fill", vec![PirExpr::Int(1), PirExpr::Int(2)]),
            ty: Ty::Int,
            line: 1,
        },
        // Mixed non-spread + spread -> certified but not rewritten.
        assign_buf(
            "mix_spread",
            PirExpr::List {
                items: vec![(false, PirExpr::Int(1)), (true, var_i("x"))],
                elem_ty: Ty::Int,
            },
        ),
    ];
    let unique = proved_unique_buffers(&pir.main_stmts);
    assert!(unique.contains("u_self") && unique.contains("u_else"));
    assert!(!unique.contains("a_item") && !unique.contains("scalar"));

    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    lower_storage_reuse(&mut pir, &mut ledger, &mut report);
    assert_eq!(report.storage_reuses, 3);
    assert!(
        ledger
            .certificates
            .iter()
            .any(|c| c.selected && c.reason.contains("uniquely owned"))
    );
    assert!(
        ledger
            .certificates
            .iter()
            .any(|c| !c.selected && c.reason.contains("aliased"))
    );
    assert!(matches!(pir.main_stmts[5], PirStmt::Assign { .. }));
}

#[test]
fn passes_cse_invalidation_and_licm_unary_if_memlimit_barriers() {
    let pir = lower(concat!(
        "fn sq(x: int): int { return x * x }\n",
        "fn add2(a: int, b: int): int { return a + b }\n",
        "fn impure(x: int): int { print(x)\n return x }\n",
    ));
    let facts = ModuleFacts::analyze(&pir);
    let sq_x = call("sq", vec![var_i("x")]);

    // Shadowing `x` via `let x = 5` invalidates `sq(x)`; impure assign clears cache.
    let mut cse = vec![
        let_i("a", sq_x.clone()),
        let_i("x", PirExpr::Int(5)),
        let_i("b", sq_x.clone()),
        PirStmt::Assign {
            name: "z".into(),
            op: AssignOp::Set,
            value: call("impure", vec![PirExpr::Int(1)]),
            ty: Ty::Int,
            line: 1,
        },
        let_i("c", sq_x.clone()),
        // Non-scalar let does not reuse cached scalar entry.
        PirStmt::Let {
            name: "ns".into(),
            ty: list_ty(),
            value: sq_x,
            input: None,
            array: None,
        },
    ];
    let mut rep = PassReport::default();
    run_pure_cse(&mut cse, &facts, &mut rep);
    assert_eq!(rep.pure_calls_reused, 0);

    // Pure unary + pure If + pure MemLimit do NOT block hoisting of later invariant.
    let pure_unary = PirExpr::Unary {
        op: UnaryOp::Neg,
        expr: Box::new(PirExpr::Int(5)),
        line: 1,
    };
    let mut licm_ok = vec![PirStmt::ForRange {
        var: "i".into(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(4),
        inclusive: false,
        body: vec![
            PirStmt::If {
                cond: PirExpr::Bool(true),
                then_body: vec![let_i("t", PirExpr::Int(1))],
                else_body: vec![let_i("e", PirExpr::Int(2))],
            },
            PirStmt::MemLimit {
                limit_bytes: 512,
                body: vec![let_i("m", PirExpr::Int(3))],
            },
            let_i("hoist_me", pure_unary),
        ],
    }];
    let mut r_ok = PassReport::default();
    run_licm(&mut licm_ok, &facts, &mut r_ok);
    assert_eq!(r_ok.invariants_hoisted, 1);

    // Impure arg in multi-arg call + MemLimit with Skip block hoisting.
    let impure_arg = call(
        "add2",
        vec![PirExpr::Int(1), call("impure", vec![PirExpr::Int(2)])],
    );
    let mut licm_blk = vec![PirStmt::ForRange {
        var: "i".into(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(4),
        inclusive: false,
        body: vec![
            PirStmt::MemLimit {
                limit_bytes: 512,
                body: vec![let_i("p", PirExpr::Int(1)), PirStmt::Skip],
            },
            let_i("no_hoist", impure_arg),
        ],
    }];
    let mut r_blk = PassReport::default();
    run_licm(&mut licm_blk, &facts, &mut r_blk);
    assert_eq!(r_blk.invariants_hoisted, 0);
}

#[test]
fn value_facts_tracks_if_memlimit_list_deps_and_call_escapes() {
    let mut pir =
        lower("fn sink(x: int): int { print(x)\n return x }\nfn f(p: int): int { return 0 }\n");
    let bin_esc = PirExpr::Binary {
        op: BinOp::Add,
        left: Box::new(call("sink", vec![var_i("e1")])),
        right: Box::new(call("sink", vec![var_i("e2")])),
        ty: Ty::Int,
        line: 1,
    };
    pir.functions[1].body = vec![
        let_i("e1", PirExpr::Int(1)),
        let_i("e2", PirExpr::Int(2)),
        let_i("e3", PirExpr::Int(3)),
        PirStmt::Let {
            name: "lst".into(),
            ty: list_ty(),
            value: PirExpr::List {
                items: vec![(false, var_i("e3"))],
                elem_ty: Ty::Int,
            },
            input: None,
            array: None,
        },
        PirStmt::If {
            cond: PirExpr::Bool(true),
            then_body: vec![let_i("in_then", PirExpr::Int(4)), PirStmt::Expr(bin_esc)],
            else_body: vec![let_i("in_else", PirExpr::Int(5))],
        },
        PirStmt::MemLimit {
            limit_bytes: 512,
            body: vec![let_i("in_mem", PirExpr::Int(6))],
        },
        PirStmt::Return(Some(PirExpr::Int(0))),
    ];
    let facts = ModuleFacts::analyze(&pir);
    let vf = compute_value_facts(&pir.functions[1], &facts);
    assert!(vf.values.contains_key("in_then"));
    assert!(vf.values.contains_key("in_else"));
    assert!(vf.values.contains_key("in_mem"));
    assert!(vf.values["lst"].proof_deps.contains("e3"));
    assert_eq!(vf.values["e3"].ownership, OwnershipKind::SharedEscaped);
    assert_eq!(vf.values["e1"].ownership, OwnershipKind::SharedEscaped);
    assert_eq!(vf.values["e2"].ownership, OwnershipKind::SharedEscaped);
}

#[test]
fn value_facts_pure_builtin_preserves_unique_and_nested_call_escapes() {
    let mut pir = lower("fn sink(x: int): int { print(x)\n return x }\nfn f(): int { return 0 }\n");
    pir.functions[1].body = vec![
        let_i("kept", PirExpr::Int(1)),
        let_i("nested", PirExpr::Int(2)),
        let_i("e_else", PirExpr::Int(3)),
        let_i("e_loop", PirExpr::Int(4)),
        PirStmt::Expr(call("abs", vec![var_i("kept")])),
        PirStmt::Expr(call("abs", vec![call("sink", vec![var_i("nested")])])),
        PirStmt::If {
            cond: PirExpr::Bool(false),
            then_body: vec![],
            else_body: vec![PirStmt::Return(Some(var_i("e_else")))],
        },
        PirStmt::ForRange {
            var: "i".into(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(1),
            inclusive: false,
            body: vec![PirStmt::Return(Some(var_i("e_loop")))],
        },
        PirStmt::Return(Some(PirExpr::Int(0))),
    ];
    let facts = ModuleFacts::analyze(&pir);
    let vf = compute_value_facts(&pir.functions[1], &facts);
    assert_eq!(vf.values["kept"].ownership, OwnershipKind::OwnedUnique);
    assert_eq!(vf.values["nested"].ownership, OwnershipKind::SharedEscaped);
    assert_eq!(vf.values["e_else"].ownership, OwnershipKind::SharedEscaped);
    assert_eq!(vf.values["e_loop"].ownership, OwnershipKind::SharedEscaped);
}

#[test]
fn stream_fusion_recurses_into_exprs_and_cond() {
    let mut pir = lower("fn f() {}\n");
    let src = var_l("xs");
    let take2 = |a: PirExpr, n: PirExpr| PirExpr::Call {
        callee: "take".into(),
        args: vec![a, n],
        ret_ty: list_ty(),
        line: 1,
    };
    let fusible = || take2(take2(src.clone(), PirExpr::Int(6)), PirExpr::Int(2));
    let mc = |r: PirExpr, m: &str, args: Vec<PirExpr>| PirExpr::MethodCall {
        receiver: Box::new(r),
        method: m.into(),
        args,
        ret_ty: list_ty(),
        line: 1,
    };
    pir.main_stmts = vec![
        PirStmt::If {
            cond: fusible(),
            then_body: vec![],
            else_body: vec![],
        },
        PirStmt::Expr(call("len", vec![fusible()])),
        PirStmt::Expr(mc(fusible(), "len", vec![fusible()])),
        PirStmt::Expr(PirExpr::Binary {
            op: BinOp::Eq,
            left: Box::new(fusible()),
            right: Box::new(fusible()),
            ty: Ty::Bool,
            line: 1,
        }),
    ];
    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    prpl_opt::lower_pure_stream_fusion(&mut pir, &mut ledger, &mut report);
    assert_eq!(report.streams_fused, 6);
}

#[test]
fn stream_fusion_rejects_malformed_take_call_and_method_chains() {
    let mut pir = lower("fn f() {}\n");
    let src = var_l("xs");
    let take2 = |a: PirExpr, n: PirExpr| PirExpr::Call {
        callee: "take".into(),
        args: vec![a, n],
        ret_ty: list_ty(),
        line: 1,
    };
    let lam1 = PirExpr::Lambda {
        params: vec![("x".into(), Ty::Int)],
        body: vec![PirStmt::Return(Some(var_i("x")))],
        ret_ty: Ty::Int,
    };
    let mc = |r: PirExpr, m: &str, args: Vec<PirExpr>| PirExpr::MethodCall {
        receiver: Box::new(r),
        method: m.into(),
        args,
        ret_ty: list_ty(),
        line: 1,
    };
    let chain = |m1: &str, a1: Vec<PirExpr>, m2: &str, a2: Vec<PirExpr>| {
        PirStmt::Expr(mc(mc(src.clone(), m1, a1), m2, a2))
    };
    let z = PirExpr::Int(0);
    pir.main_stmts = vec![
        PirStmt::Expr(take2(take2(src.clone(), PirExpr::Int(4)), var_i("n"))),
        PirStmt::Expr(take2(take2(src.clone(), var_i("n")), PirExpr::Int(2))),
        PirStmt::Expr(call("take", vec![src.clone()])),
        PirStmt::Expr(take2(call("take", vec![src.clone()]), PirExpr::Int(2))),
        PirStmt::Expr(call(
            "map",
            vec![call("other", vec![src.clone(), lam1.clone()]), lam1.clone()],
        )),
        PirStmt::Expr(call(
            "map",
            vec![call("map", vec![src.clone()]), lam1.clone()],
        )),
        PirStmt::Expr(call(
            "map",
            vec![call("map", vec![src.clone(), z.clone()]), PirExpr::Int(1)],
        )),
        chain("filter", vec![z.clone()], "map", vec![lam1.clone()]),
        chain("filter", vec![lam1.clone()], "map", vec![z.clone()]),
        chain("map", vec![z.clone()], "filter", vec![lam1.clone()]),
        chain("map", vec![lam1.clone()], "filter", vec![z.clone()]),
        chain("filter", vec![z.clone()], "filter", vec![lam1.clone()]),
        chain("filter", vec![lam1.clone()], "filter", vec![z.clone()]),
        chain(
            "map",
            vec![z.clone()],
            "reduce",
            vec![z.clone(), lam1.clone()],
        ),
        chain(
            "map",
            vec![lam1.clone()],
            "reduce",
            vec![z.clone(), PirExpr::Int(1)],
        ),
        chain(
            "filter",
            vec![z.clone()],
            "reduce",
            vec![z.clone(), lam1.clone()],
        ),
        chain("filter", vec![lam1], "reduce", vec![z, PirExpr::Int(1)]),
    ];
    let mut ledger = PcoLedger::new();
    let mut report = OptReport::default();
    prpl_opt::lower_pure_stream_fusion(&mut pir, &mut ledger, &mut report);
    assert_eq!(report.streams_fused, 0);
}
