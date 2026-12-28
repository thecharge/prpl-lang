use super::*;
use crate::emit_c11;
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::ast::{BinOp, UnaryOp};
use prpl_syntax::parse;

#[test]
fn sequential_waves_follow_the_vm_for_auto_and_fixed_caps() {
    for (cap, width) in [("auto", 1), ("1", 1), ("3", 3)] {
        let source = format!("let out = for i in 0..7 cap {cap} {{ yield i }}\nprint(out)");
        let parsed = parse(&source, "wave.prpl");
        assert!(parsed.diags.is_empty());
        let checked = check_program(&parsed.program, "wave.prpl");
        let c = emit_c11(&lower_program(&parsed.program, &checked), None).unwrap();
        assert!(c.contains(&format!(">= UINT64_C({width})) ?")), "{cap}");
        assert!(c.contains(&format!("+ INT64_C({width}) - 1 :")), "{cap}");
    }
}

#[test]
fn test_collect_expr_vars_all_forms() {
    let expr = PirExpr::Call {
        callee: "work".into(),
        line: 1,
        args: vec![
            PirExpr::Unary {
                line: 1,
                op: UnaryOp::Neg,
                expr: Box::new(PirExpr::Var("u".into(), Ty::Int)),
            },
            PirExpr::Spread(Box::new(PirExpr::Var("sp".into(), Ty::Int))),
            PirExpr::Binary {
                op: BinOp::Add,
                left: Box::new(PirExpr::Var("l".into(), Ty::Int)),
                right: Box::new(PirExpr::Var("r".into(), Ty::Int)),
                ty: Ty::Int,
                line: 1,
            },
            PirExpr::Index {
                line: 1,
                base: Box::new(PirExpr::Var("arr".into(), Ty::Int)),
                index: Box::new(PirExpr::Var("idx".into(), Ty::Int)),
                ty: Ty::Int,
            },
            PirExpr::MethodCall {
                line: 1,
                receiver: Box::new(PirExpr::Var("obj".into(), Ty::Text)),
                method: "byte_at".into(),
                args: vec![PirExpr::Var("argm".into(), Ty::Int)],
                ret_ty: Ty::Int,
            },
        ],
        ret_ty: Ty::Int,
    };
    let mut vars = BTreeSet::new();
    ValEmitter::collect_cap_vars(&[], Some(&expr), "", &mut vars);
    for k in ["u", "sp", "l", "r", "arr", "idx", "obj", "argm"] {
        assert!(vars.contains(k), "missing {k}");
    }
}

#[test]
fn test_cap_for_parallel_vs_sequential_modes() {
    let fixed_src = r"
fn work(x: int, k: int): int { return x + k }
fn text_work(x: int): text { return `ok` }
let k = 10
let par_fixed = for i in 0..4 cap 4 { yield work(i, k) }
let seq_cap1 = for i in 0..4 cap 1 { yield work(i, k) }
let seq_text = for i in 0..4 cap 4 { yield text_work(i) }
print(len(par_fixed) + len(seq_cap1) + len(seq_text))
";
    let parsed = parse(fixed_src, "cap_fixed.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "cap_fixed.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c = emit_c11(&pir, None).expect("emit c11");
    assert!(
        c.contains("g_prpl_is_worker_thread = true;")
            && c.contains("PRPL_OBSERVE_CAP(start, _wi, prpl_stride, prpl_lane)")
            && !c.contains("_cleanup_tls"),
        "only actual pool threads own worker cleanup, including during nested dispatch"
    );
    assert!(c.contains("INT64_C(4)"), "cap 4 must emit fixed cap 4");
    assert!(
        !c.contains("(int64_t)sysconf(_SC_NPROCESSORS_ONLN) > 0"),
        "cap 4 must not use cap-0 dynamic sysconf width"
    );
    assert!(c.contains("cap_k"), "captured local k must be hoisted");
    assert_eq!(
        c.matches("_entry, &").count(),
        1,
        "only par_fixed uses pthreads"
    );

    let auto_src = r"
fn work(x: int): int { return x + 1 }
let par_auto = for i in 0..4 cap 0 { yield work(i) }
print(len(par_auto))
";
    let p2 = parse(auto_src, "cap_auto.prpl");
    let c2 = emit_c11(
        &lower_program(&p2.program, &check_program(&p2.program, "cap_auto.prpl")),
        None,
    )
    .expect("emit cap 0");
    assert!(
        c2.contains("(int64_t)sysconf(_SC_NPROCESSORS_ONLN) > 0"),
        "cap 0 must query online processors"
    );
    assert_eq!(c2.matches("_entry, &").count(), 1);
}

#[test]
fn assignment_helpers_distinguish_replacement_and_arithmetic() {
    for (op, expected) in [
        (AssignOp::Set, None),
        (AssignOp::Add, Some("pv_add")),
        (AssignOp::Sub, Some("pv_sub")),
        (AssignOp::Mul, Some("pv_mul")),
        (AssignOp::Div, Some("pv_div")),
    ] {
        assert_eq!(assignment_operator(op), expected);
    }
}
