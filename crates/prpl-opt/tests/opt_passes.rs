//! Integration & mutant-killing tests for `crates/prpl-opt` (`Task 11.1`).

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::{Ty, check_program};
use prpl_opt::{StreamStage, fuse_stream_pipeline, optimize_pir};
use prpl_pir::{PirExpr, PirStmt, lower_program};
use prpl_syntax::ast::BinOp;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use tempfile::tempdir;

#[test]
fn optimizer_inlines_folds_prunes_and_matches_vm_natively() {
    let src = r#"
fn double_plus(x: int): int {
    return x * 2 + 1
}

let a = double_plus(5 + 3)
let mut total = a
if true {
    total += double_plus(10)
} else {
    total += 9999
}
let zero_id = total + 0
let one_id = zero_id * 1
assert(one_id == 38, "optimized math matches unoptimized")
print("opt={one_id}")
"#;
    let parsed = parse(src, "opt.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "opt.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let (opt_pir, rep) = optimize_pir(&pir).expect("optimize pir");
    assert!(
        rep.calls_inlined >= 2,
        "expected >=2 inlined calls: {rep:?}"
    );
    assert!(rep.constants_folded >= 4, "expected >=4 folds: {rep:?}");
    assert_eq!(rep.dead_branches_pruned, 1);
    assert!(rep.stack_promoted_locals >= 2);

    // Compile BOTH unoptimized and optimized PIR to C11 and assert bit-identical stdout vs VM
    let dir = tempdir().expect("tmp");
    let unopt_bin = dir.path().join("unopt");
    let opt_bin = dir.path().join("opt");
    compile_c11_to_binary(&emit_c11(&pir, None).expect("unopt c"), &unopt_bin).expect("cc unopt");
    compile_c11_to_binary(&emit_c11(&opt_pir, None).expect("opt c"), &opt_bin).expect("cc opt");

    let out_u = Command::new(&unopt_bin).output().expect("run unopt");
    let out_o = Command::new(&opt_bin).output().expect("run opt");
    let vm = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(String::from_utf8_lossy(&out_u.stdout), vm.stdout);
    assert_eq!(String::from_utf8_lossy(&out_o.stdout), vm.stdout);
    assert_eq!(vm.stdout, "opt=38\n");
}

#[test]
fn optimizer_preserves_overflow_and_div_by_zero_faults() {
    let src = "let x = 1\n";
    let parsed = parse(src, "fault.prpl");
    let checked = check_program(&parsed.program, "fault.prpl");
    let mut pir = lower_program(&parsed.program, &checked);
    pir.main_stmts.push(PirStmt::Let {
        name: "ovf".to_owned(),
        ty: Ty::Int,
        value: PirExpr::Binary {
            op: BinOp::Add,
            left: Box::new(PirExpr::Int(i64::MAX)),
            right: Box::new(PirExpr::Int(1)),
            ty: Ty::Int,
        },
    });
    pir.main_stmts.push(PirStmt::Let {
        name: "div0".to_owned(),
        ty: Ty::Int,
        value: PirExpr::Binary {
            op: BinOp::Div,
            left: Box::new(PirExpr::Int(10)),
            right: Box::new(PirExpr::Int(0)),
            ty: Ty::Int,
        },
    });

    let (opt, rep) = optimize_pir(&pir).expect("optimize");
    assert_eq!(rep.constants_folded, 0, "must never fold overflow or div0");
    assert!(matches!(
        opt.main_stmts[1],
        PirStmt::Let {
            value: PirExpr::Binary { .. },
            ..
        }
    ));
    assert!(matches!(
        opt.main_stmts[2],
        PirStmt::Let {
            value: PirExpr::Binary { .. },
            ..
        }
    ));
}

#[test]
fn bounds_elimination_and_stream_fusion_work() {
    let src = "let x = 1\n";
    let parsed = parse(src, "bounds.prpl");
    let checked = check_program(&parsed.program, "bounds.prpl");
    let mut pir = lower_program(&parsed.program, &checked);
    pir.main_stmts.push(PirStmt::ForRange {
        var: "i".to_owned(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(4),
        body: vec![PirStmt::Expr(PirExpr::Index {
            base: Box::new(PirExpr::Var("xs".to_owned(), Ty::Int)),
            index: Box::new(PirExpr::Var("i".to_owned(), Ty::Int)),
            ty: Ty::Int,
        })],
    });
    let (_, rep) = optimize_pir(&pir).expect("optimize");
    assert_eq!(rep.bounds_checks_eliminated, 1);

    let fused = fuse_stream_pipeline(&[
        StreamStage::Map("square".to_owned()),
        StreamStage::Filter("is_even".to_owned()),
        StreamStage::Take(20),
        StreamStage::Take(5),
    ]);
    assert_eq!(fused.allocations_eliminated, 3);
    assert_eq!(fused.stages.len(), 3);
    assert_eq!(fused.stages[2], StreamStage::Take(5));
}

#[test]
fn all_fold_operators_recursion_guard_and_escape_analysis_are_exact() {
    let src = r#"
fn rec(n: int): int {
    return rec(n)
}
fn ret_local(x: int): int {
    let kept = x
    return kept
}
let s1 = 10 - 3
let s2 = 6 * 7
let s3 = 20 / 4
let s4 = 23 % 5
let s5 = -9
let b1 = !false
let b2 = true && false
let b3 = false || true
let c1 = 1 == 1
let c2 = 1 != 2
let c3 = 1 < 2
let c4 = 2 <= 2
let c5 = 3 > 2
let c6 = 3 >= 3
let b_eq = true == true
let b_ne = true != false
if false {
    let dead = 1
} else {
    let alive = 2 - 0
}
assert(s1 == 7 && s2 == 42 && s3 == 5 && s4 == 3 && s5 == -9, "arith")
assert(b1 && !b2 && b3 && c1 && c2 && c3 && c4 && c5 && c6 && b_eq && b_ne, "bool")
"#;
    let parsed = parse(src, "all_ops.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "all_ops.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let (opt, rep) = optimize_pir(&pir).expect("opt");
    assert_eq!(rep.calls_inlined, 0, "recursive fn must not be inlined");
    assert_eq!(rep.dead_branches_pruned, 1);
    assert!(rep.constants_folded >= 16);
    // `ret_local` returns `kept`, so `kept` escapes and must NOT be counted as stack-promoted
    let total_main_lets = opt
        .main_stmts
        .iter()
        .filter(|s| matches!(s, PirStmt::Let { .. }))
        .count();
    assert_eq!(rep.stack_promoted_locals, total_main_lets);

    // Assert exact folded AST values for every operator to kill fold_bin_const / fold_expr mutants
    let mut folded_map = std::collections::BTreeMap::new();
    for s in &opt.main_stmts {
        if let PirStmt::Let { name, value, .. } = s {
            folded_map.insert(name.as_str(), value.clone());
        }
    }
    assert!(matches!(folded_map.get("s1"), Some(PirExpr::Int(7))));
    assert!(matches!(folded_map.get("s2"), Some(PirExpr::Int(42))));
    assert!(matches!(folded_map.get("s3"), Some(PirExpr::Int(5))));
    assert!(matches!(folded_map.get("s4"), Some(PirExpr::Int(3))));
    assert!(matches!(folded_map.get("s5"), Some(PirExpr::Int(-9))));
    assert!(matches!(folded_map.get("b1"), Some(PirExpr::Bool(true))));
    assert!(matches!(folded_map.get("b2"), Some(PirExpr::Bool(false))));
    assert!(matches!(folded_map.get("b3"), Some(PirExpr::Bool(true))));
    assert!(matches!(folded_map.get("c1"), Some(PirExpr::Bool(true))));
    assert!(matches!(folded_map.get("c2"), Some(PirExpr::Bool(true))));
    assert!(matches!(folded_map.get("c3"), Some(PirExpr::Bool(true))));
    assert!(matches!(folded_map.get("c4"), Some(PirExpr::Bool(true))));
    assert!(matches!(folded_map.get("c5"), Some(PirExpr::Bool(true))));
    assert!(matches!(folded_map.get("c6"), Some(PirExpr::Bool(true))));
    assert!(matches!(folded_map.get("b_eq"), Some(PirExpr::Bool(true))));
    assert!(matches!(folded_map.get("b_ne"), Some(PirExpr::Bool(true))));
}

#[test]
fn killer_edge_cases_inlining_and_bounds() {
    let src = r#"
fn id(x: int): int {
    return -x
}
fn nested(x: int): int {
    return id(x) + 1
}
fn rec_bin(n: int): int {
    return 1 + rec_bin(n - 1)
}
fn rec_un(n: int): int {
    return -rec_un(n)
}
fn escape_if(flag: bool, x: int): int {
    let a = x
    let b = x + 1
    if flag {
        return a
    }
    return 0
}
let mut k = 0
for k < 2 {
    k += id(0 + 1)
}
for j in 0..(1 + 2) {
    print("v={nested(j + 0)}")
}
"#;
    let parsed = parse(src, "killers.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "killers.prpl");
    let mut pir = lower_program(&parsed.program, &checked);
    pir.main_stmts.push(PirStmt::Assert {
        cond: PirExpr::Binary {
            op: BinOp::Lt,
            left: Box::new(PirExpr::Var("idx".to_owned(), Ty::Int)),
            right: Box::new(PirExpr::Int(10)),
            ty: Ty::Bool,
        },
        message: "in bounds".to_owned(),
        line: 1,
    });
    pir.main_stmts.push(PirStmt::Expr(PirExpr::Binary {
        op: BinOp::Add,
        left: Box::new(PirExpr::Index {
            base: Box::new(PirExpr::Var("xs".to_owned(), Ty::Int)),
            index: Box::new(PirExpr::Var("idx".to_owned(), Ty::Int)),
            ty: Ty::Int,
        }),
        right: Box::new(PirExpr::Unary {
            op: prpl_syntax::ast::UnaryOp::Neg,
            expr: Box::new(PirExpr::Index {
                base: Box::new(PirExpr::Var("xs".to_owned(), Ty::Int)),
                index: Box::new(PirExpr::Var("idx".to_owned(), Ty::Int)),
                ty: Ty::Int,
            }),
        }),
        ty: Ty::Int,
    }));
    let (_, rep) = optimize_pir(&pir).expect("opt");
    assert!(rep.calls_inlined >= 3, "rep: {rep:?}");
    assert_eq!(rep.bounds_checks_eliminated, 2);
}

#[test]
fn killer_edge_cases_identities_and_false_comparisons() {
    let src = r"
let k = 5
let eq_f = 1 == 2
let ne_f = 1 != 1
let lt_f = 2 < 2
let lt_f2 = 3 < 2
let le_f = 3 <= 2
let gt_f = 2 > 2
let gt_f2 = 1 > 2
let ge_f = 1 >= 2
let ba_t = true && true
let bo_f = false || false
let beq_f = true == false
let bne_f = false != false
let keep_mul0 = k * 0
let keep_add1 = k + 1
let drop_sub0 = k - 0
let drop_mul1 = k * 1
";
    let parsed = parse(src, "ids.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "ids.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let (opt, _) = optimize_pir(&pir).expect("opt");

    let mut m = std::collections::BTreeMap::new();
    for s in &opt.main_stmts {
        if let PirStmt::Let { name, value, .. } = s {
            m.insert(name.as_str(), value.clone());
        }
    }
    assert!(matches!(m.get("eq_f"), Some(PirExpr::Bool(false))));
    assert!(matches!(m.get("ne_f"), Some(PirExpr::Bool(false))));
    assert!(matches!(m.get("lt_f"), Some(PirExpr::Bool(false))));
    assert!(matches!(m.get("lt_f2"), Some(PirExpr::Bool(false))));
    assert!(matches!(m.get("le_f"), Some(PirExpr::Bool(false))));
    assert!(matches!(m.get("gt_f"), Some(PirExpr::Bool(false))));
    assert!(matches!(m.get("gt_f2"), Some(PirExpr::Bool(false))));
    assert!(matches!(m.get("ge_f"), Some(PirExpr::Bool(false))));
    assert!(matches!(m.get("ba_t"), Some(PirExpr::Bool(true))));
    assert!(matches!(m.get("bo_f"), Some(PirExpr::Bool(false))));
    assert!(matches!(m.get("beq_f"), Some(PirExpr::Bool(false))));
    assert!(matches!(m.get("bne_f"), Some(PirExpr::Bool(false))));
    assert!(matches!(
        m.get("keep_mul0"),
        Some(PirExpr::Binary { op: BinOp::Mul, .. })
    ));
    assert!(matches!(
        m.get("keep_add1"),
        Some(PirExpr::Binary { op: BinOp::Add, .. })
    ));
    assert!(matches!(m.get("drop_sub0"), Some(PirExpr::Var(n, _)) if n == "k"));
    assert!(matches!(m.get("drop_mul1"), Some(PirExpr::Var(n, _)) if n == "k"));
}
