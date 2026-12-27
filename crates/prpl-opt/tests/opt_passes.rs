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
    let src = r"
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
assert(one_id == 38, `optimized math matches unoptimized`)
print(`opt={one_id}`)
";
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
        input: None,
        array: None,
        name: "ovf".to_owned(),
        ty: Ty::Int,
        value: PirExpr::Binary {
            op: BinOp::Add,
            left: Box::new(PirExpr::Int(i64::MAX)),
            right: Box::new(PirExpr::Int(1)),
            ty: Ty::Int,
            line: 1,
        },
    });
    pir.main_stmts.push(PirStmt::Let {
        input: None,
        array: None,
        name: "div0".to_owned(),
        ty: Ty::Int,
        value: PirExpr::Binary {
            op: BinOp::Div,
            left: Box::new(PirExpr::Int(10)),
            right: Box::new(PirExpr::Int(0)),
            ty: Ty::Int,
            line: 1,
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
        inclusive: false,
        var: "i".to_owned(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(4),
        body: vec![PirStmt::Expr(PirExpr::Index {
            line: 1,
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

fn collect_main_lets(stmts: &[PirStmt]) -> std::collections::BTreeMap<&str, PirExpr> {
    let mut map = std::collections::BTreeMap::new();
    for s in stmts {
        if let PirStmt::Let { name, value, .. } = s {
            map.insert(name.as_str(), value.clone());
        }
    }
    map
}

fn assert_folded_ints(map: &std::collections::BTreeMap<&str, PirExpr>, expected: &[(&str, i64)]) {
    for &(name, val) in expected {
        assert!(
            matches!(map.get(name), Some(PirExpr::Int(v)) if *v == val),
            "expected {name} to fold to Int({val}), got {:?}",
            map.get(name)
        );
    }
}

fn assert_folded_bools(map: &std::collections::BTreeMap<&str, PirExpr>, expected: &[(&str, bool)]) {
    for &(name, val) in expected {
        assert!(
            matches!(map.get(name), Some(PirExpr::Bool(v)) if *v == val),
            "expected {name} to fold to Bool({val}), got {:?}",
            map.get(name)
        );
    }
}

#[test]
fn all_fold_operators_recursion_guard_and_escape_analysis_are_exact() {
    let src = r"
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
assert(s1 == 7 && s2 == 42 && s3 == 5 && s4 == 3 && s5 == -9, `arith`)
assert(b1 && !b2 && b3 && c1 && c2 && c3 && c4 && c5 && c6 && b_eq && b_ne, `bool`)
";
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
    let folded_map = collect_main_lets(&opt.main_stmts);
    assert_folded_ints(&folded_map, &[("s1", 7), ("s2", 42), ("s4", 3), ("s5", -9)]);
    assert!(
        matches!(
            folded_map.get("s3"),
            Some(PirExpr::Binary { op: BinOp::Div, .. })
        ),
        "RS6: Int / Int must not be folded by the optimizer"
    );
    assert_folded_bools(
        &folded_map,
        &[
            ("b1", true),
            ("b2", false),
            ("b3", true),
            ("c1", true),
            ("c2", true),
            ("c3", true),
            ("c4", true),
            ("c5", true),
            ("c6", true),
            ("b_eq", true),
            ("b_ne", true),
        ],
    );
}

#[test]
fn killer_edge_cases_inlining_and_bounds() {
    let src = r"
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
    print(`v={nested(j + 0)}`)
}
";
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
            line: 1,
        },
        message: PirExpr::Text("in bounds".to_owned()),
        line: 1,
    });
    pir.main_stmts.push(PirStmt::Expr(PirExpr::Binary {
        line: 1,
        op: BinOp::Add,
        left: Box::new(PirExpr::Index {
            line: 1,
            base: Box::new(PirExpr::Var("xs".to_owned(), Ty::Int)),
            index: Box::new(PirExpr::Var("idx".to_owned(), Ty::Int)),
            ty: Ty::Int,
        }),
        right: Box::new(PirExpr::Unary {
            line: 1,
            op: prpl_syntax::ast::UnaryOp::Neg,
            expr: Box::new(PirExpr::Index {
                line: 1,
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

    let m = collect_main_lets(&opt.main_stmts);
    assert_folded_bools(
        &m,
        &[
            ("eq_f", false),
            ("ne_f", false),
            ("lt_f", false),
            ("lt_f2", false),
            ("le_f", false),
            ("gt_f", false),
            ("gt_f2", false),
            ("ge_f", false),
            ("ba_t", true),
            ("bo_f", false),
            ("beq_f", false),
            ("bne_f", false),
        ],
    );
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

#[test]
fn only_builtin_take_can_fuse_nested_calls() {
    let expression = "let result = take(take(42, 3), 2)";
    for (declaration, expected) in [
        ("", 1),
        ("fn unrelated(): int { return 0 }", 1),
        (
            "fn take(x: int, n: int): int { let y = x + n\nreturn y }",
            0,
        ),
    ] {
        let source = format!("{declaration}\n{expression}");
        let parsed = parse(&source, "fusion.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let pir = lower_program(
            &parsed.program,
            &check_program(&parsed.program, "fusion.prpl"),
        );
        let (optimized, report) = optimize_pir(&pir).unwrap();
        assert_eq!(report.streams_fused, expected, "{source}");
        if expected == 0 {
            let PirStmt::Let {
                value: PirExpr::Call { args, .. },
                ..
            } = &optimized.main_stmts[0]
            else {
                panic!("expected outer call")
            };
            assert!(matches!(&args[0], PirExpr::Call { callee, .. } if callee == "take"));
        }
    }
}

#[test]
fn leaf_inlining_preserves_free_variables_in_either_operand() {
    for expression in ["x + captured", "captured + x"] {
        let source = format!(
            "let captured = 2\nfn sum(x: int): int {{ return {expression} }}\nlet result = sum(3)"
        );
        let parsed = parse(&source, "capture.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let pir = lower_program(
            &parsed.program,
            &check_program(&parsed.program, "capture.prpl"),
        );
        let (_, report) = optimize_pir(&pir).unwrap();
        assert_eq!(report.calls_inlined, 0, "{expression}");
    }
}

#[test]
fn fold_recurses_into_method_calls_indices_cap_for_and_mem_limit() {
    let src = r"
use `std/bits`
use `std/mem`

fn mix(x: int): int {
    return bits.wrap_mul(x, -4658895280553007687)
}

fn main() {
    mem.limit(14<MB>) {
        let mut xs = [0 + 1, 1 * 2]
        xs[1 - 1] = 2 + 3
        let r = for i in 0..2 cap 2 {
            yield mix(xs[0])
        }
        print(len(r))
        return true
    } or exit `oom`
}
";
    let parsed = prpl_syntax::parse(src, "fold_deep.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "fold_deep.prpl");
    let pir = prpl_pir::lower_program(&parsed.program, &checked);
    let (opt, report) = optimize_pir(&pir).expect("optimize_pir");
    assert!(
        report.constants_folded >= 4,
        "expected >=4 deep constant folds inside MethodCall/Index/List/MemLimit/CapFor, got {}",
        report.constants_folded
    );
    // Verify negative literal inside bits.wrap_mul was folded to PirExpr::Int(-4658895280553007687)
    let mix_fn = opt.functions.iter().find(|f| f.name == "mix").unwrap();
    let rendered = format!("{:?}", mix_fn.body);
    assert!(
        rendered.contains("-4658895280553007687"),
        "expected folded negative literal in mix body: {rendered}"
    );
    assert!(
        !rendered.contains("Unary"),
        "expected UnaryOp::Neg on literal to be eliminated: {rendered}"
    );
}

fn folded_body(body: &str) -> (Vec<PirStmt>, prpl_opt::OptReport) {
    let src = format!("fn sample(x: int, raw: text): int {{\n{body}\n}}");
    let parsed = parse(&src, "fold.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "fold.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    let (mut optimized, report) = optimize_pir(&pir).expect("valid optimized PIR");
    (optimized.functions.remove(0).body, report)
}

#[test]
fn folding_updates_both_sides_of_indexed_writes_and_both_parts_of_iteration() {
    let (body, report) = folded_body(
        "let mut values = [0]
         values[1 - 1] = 4 + 5
         for n in [2 + 3] { values[0] += 6 + 7 }
         return values[0]",
    );
    let [
        _,
        PirStmt::AssignTarget {
            target: PirExpr::Index { index, .. },
            value: PirExpr::Int(9),
            ..
        },
        PirStmt::ForEach {
            iter: PirExpr::List { items, .. },
            body: inner,
            ..
        },
        _,
    ] = body.as_slice()
    else {
        panic!("missing folded assignment or iteration: {body:?}");
    };
    assert!(matches!(**index, PirExpr::Int(0)));
    assert!(matches!(items.as_slice(), [(false, PirExpr::Int(5))]));
    assert!(matches!(
        inner.as_slice(),
        [PirStmt::AssignTarget {
            value: PirExpr::Int(13),
            ..
        }]
    ));
    assert_eq!(report.constants_folded, 4);
}

#[test]
fn folding_visits_method_receivers_and_indexed_values() {
    let (body, report) = folded_body(
        "let found = [1 + 2].contains(x)
         return [3 + 4][2 - 2]",
    );
    let [
        PirStmt::Let {
            value: PirExpr::MethodCall { receiver, .. },
            ..
        },
        PirStmt::Return(Some(PirExpr::Index { base, index, .. })),
    ] = body.as_slice()
    else {
        panic!("missing nested expression: {body:?}");
    };
    for (expr, expected) in [(receiver, 3), (base, 7)] {
        let PirExpr::List { items, .. } = expr.as_ref() else {
            panic!("expected a list")
        };
        assert!(matches!(items.as_slice(), [(false, PirExpr::Int(v))] if *v == expected));
    }
    assert!(matches!(**index, PirExpr::Int(0)));
    assert_eq!(report.constants_folded, 3);
}

#[test]
fn folding_visits_fallbacks_and_all_ternary_operands() {
    let (body, report) = folded_body(
        "let fallback = raw as int or (4 + 5)
         return (2 == 2) ? 5 + 6 : 6 + 7",
    );
    let [
        PirStmt::Let {
            value: PirExpr::OrElse { fallback, .. },
            ..
        },
        PirStmt::Return(Some(PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        })),
    ] = body.as_slice()
    else {
        panic!("missing fallback or ternary: {body:?}");
    };
    assert!(matches!(**fallback, PirExpr::Int(9)));
    assert!(matches!(**cond, PirExpr::Bool(true)));
    assert!(matches!(**then_expr, PirExpr::Int(11)));
    assert!(matches!(**else_expr, PirExpr::Int(13)));
    assert_eq!(report.constants_folded, 4);
}

#[test]
fn folding_prunes_only_known_branches_and_preserves_local_scope() {
    for (condition, selected) in [("true", 1), ("false", 2)] {
        let (body, report) = folded_body(&format!(
            "if {condition} {{ return 1 }} else {{ return 2 }}"
        ));
        assert!(
            matches!(body.as_slice(), [PirStmt::Return(Some(PirExpr::Int(v)))] if *v == selected)
        );
        assert_eq!(report.dead_branches_pruned, 1);
    }
    for condition in ["true", "false", "x > 0"] {
        let (body, report) = folded_body(&format!(
            "if {condition} {{\nlet a = 1\nreturn a\n}} else {{\nlet b = 2\nreturn b\n}}"
        ));
        let [
            PirStmt::If {
                then_body,
                else_body,
                ..
            },
        ] = body.as_slice()
        else {
            panic!("local binding escaped the chosen branch: {body:?}");
        };
        assert_eq!(then_body.len(), if condition == "false" { 0 } else { 2 });
        assert_eq!(else_body.len(), if condition == "true" { 0 } else { 2 });
        assert_eq!(
            report.dead_branches_pruned,
            usize::from(condition != "x > 0")
        );
    }
}

#[test]
fn folding_left_identities_only_removes_the_neutral_operator() {
    for (expr, op, literal) in [
        ("0 + x", None, 0),
        ("0 - x", Some(BinOp::Sub), 0),
        ("1 * x", None, 1),
        ("1 + x", Some(BinOp::Add), 1),
    ] {
        let (body, report) = folded_body(&format!("return {expr}"));
        assert_eq!(report.constants_folded, usize::from(op.is_none()), "{expr}");
        let [PirStmt::Return(Some(value))] = body.as_slice() else {
            panic!("missing return")
        };
        let variable = if let Some(expected) = op {
            let PirExpr::Binary {
                op, left, right, ..
            } = value
            else {
                panic!("lost {expr}")
            };
            assert_eq!(*op, expected);
            assert!(matches!(**left, PirExpr::Int(v) if v == literal));
            right.as_ref()
        } else {
            value
        };
        assert!(matches!(variable, PirExpr::Var(name, Ty::Int) if name == "x"));
    }
}
