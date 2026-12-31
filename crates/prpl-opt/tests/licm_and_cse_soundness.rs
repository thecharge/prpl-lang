#![forbid(unsafe_code)]
//! Soundness tests for `licm_for_range` impure bounds and `run_pure_cse` string-key collisions.

use prpl_check::{Ty, check_program};
use prpl_opt::{ModuleFacts, PassReport, run_licm, run_pure_cse};
use prpl_pir::{PirExpr, PirModule, PirStmt, lower_program};
use prpl_syntax::parse;

fn lower(src: &str) -> PirModule {
    let parsed = parse(src, "opt_soundness.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "opt_soundness.prpl");
    lower_program(&parsed.program, &checked)
}

fn call(callee: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::Call {
        callee: callee.into(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    }
}

fn let_int(name: &str, value: PirExpr) -> PirStmt {
    PirStmt::Let {
        name: name.into(),
        ty: Ty::Int,
        value,
        input: None,
        array: None,
    }
}

#[test]
fn licm_for_range_does_not_duplicate_impure_bounds() {
    let pir = lower(
        "fn next_bound(): int { print(`tick`)\n return 3 }\nfn sq(x: int): int { return x * x }\n",
    );
    let facts = ModuleFacts::analyze(&pir);
    let impure_bound = call("next_bound", vec![]);
    let pure_inv = let_int("k", call("sq", vec![PirExpr::Int(5)]));

    let mut stmts_end = vec![PirStmt::ForRange {
        var: "i".into(),
        start: PirExpr::Int(0),
        end: impure_bound.clone(),
        inclusive: false,
        body: vec![pure_inv.clone()],
    }];
    let mut report = PassReport::default();
    run_licm(&mut stmts_end, &facts, &mut report);
    assert_eq!(report.invariants_hoisted, 0);
    assert!(matches!(&stmts_end[0], PirStmt::ForRange { .. }));

    let mut stmts_start = vec![PirStmt::ForRange {
        var: "i".into(),
        start: impure_bound,
        end: PirExpr::Int(5),
        inclusive: false,
        body: vec![pure_inv],
    }];
    run_licm(&mut stmts_start, &facts, &mut report);
    assert_eq!(report.invariants_hoisted, 0);
    assert!(matches!(&stmts_start[0], PirStmt::ForRange { .. }));
}

#[test]
fn pure_cse_string_arguments_do_not_collide_across_commas() {
    let pir = lower("fn f(a: text, b: text): int { return 1 }\n");
    let facts = ModuleFacts::analyze(&pir);
    let single_with_comma = call("f", vec![PirExpr::Text("a,s:b".into())]);
    let single_with_len_prefix = call("f", vec![PirExpr::Text("a,s:1:b".into())]);
    let two_args = call(
        "f",
        vec![PirExpr::Text("a".into()), PirExpr::Text("b".into())],
    );

    let mut stmts = vec![
        let_int("x1", single_with_comma.clone()),
        let_int("x2", single_with_len_prefix),
        let_int("x3", two_args),
        let_int("x4", single_with_comma),
    ];
    let mut report = PassReport::default();
    run_pure_cse(&mut stmts, &facts, &mut report);
    assert_eq!(report.pure_calls_reused, 1);
    assert!(matches!(
        &stmts[1],
        PirStmt::Let {
            value: PirExpr::Call { .. },
            ..
        }
    ));
    assert!(matches!(
        &stmts[2],
        PirStmt::Let {
            value: PirExpr::Call { .. },
            ..
        }
    ));
    assert!(matches!(&stmts[3], PirStmt::Let { value: PirExpr::Var(v, _), .. } if v == "x1"));
}
