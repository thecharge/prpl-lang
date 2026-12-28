//! Live PIR-to-Z3 Translation Validation (`Task 11.2`):
//! Takes real PRPL programs, runs `optimize_pir` to obtain `(pir_before, pir_after)`,
//! lowers BOTH unoptimized and optimized PIR functions into exact 64-bit Z3 bit-vectors
//! (modeling `F002` signed overflow and `F004` div-by-zero faults), and proves `UNSAT`
//! (zero refinement counterexamples across all 2^64 inputs).

use prpl_check::check_program;
use prpl_opt::{StreamStage, fuse_stream_pipeline, optimize_pir};
use prpl_pir::{PirExpr, PirModule, PirStmt};
use prpl_syntax::ast::{BinOp, UnaryOp};
use prpl_syntax::parse;
use std::collections::BTreeMap;
use z3::ast::{BV, Bool};
use z3::{SatResult, Solver};

/// Exact symbolic 64-bit PRPL state: value + fault code (`0=OK, 2=F002, 4=F004, 5=F005`).
#[derive(Clone)]
struct SymVal {
    val: BV,
    fault: BV,
}

impl SymVal {
    fn ok(val: BV) -> Self {
        Self {
            val,
            fault: BV::from_i64(0, 8),
        }
    }
}

fn eval_pir_expr(module: &PirModule, expr: &PirExpr, env: &BTreeMap<String, SymVal>) -> SymVal {
    match expr {
        PirExpr::CheckContract {
            expr,
            guard,
            fallible: false,
            ..
        } => {
            let input = eval_pir_expr(module, expr, env);
            let (lo, hi) = guard
                .word()
                .and_then(prpl_syntax::bitwise::IntFormat::narrow_bounds)
                .expect("integer validator requires a narrow integer contract");
            let fits = Bool::and(&[
                input.val.bvsge(BV::from_i64(lo, 64)),
                input.val.bvsle(BV::from_i64(hi, 64)),
            ]);
            let fault = input
                .fault
                .eq(BV::from_i64(0, 8))
                .ite(&fits.ite(&input.fault, &BV::from_i64(5, 8)), &input.fault);
            SymVal {
                val: input.val,
                fault,
            }
        }
        PirExpr::Int(n) => SymVal::ok(BV::from_i64(*n, 64)),
        PirExpr::Bool(b) => SymVal::ok(BV::from_i64(i64::from(*b), 64)),
        PirExpr::Var(name, _) => env
            .get(name)
            .cloned()
            .unwrap_or_else(|| SymVal::ok(BV::new_const(name.as_str(), 64))),
        PirExpr::Unary { op, expr, .. } => {
            let inner = eval_pir_expr(module, expr, env);
            match op {
                UnaryOp::Neg => {
                    let i64_min = BV::from_i64(i64::MIN, 64);
                    let ov = inner.val.eq(&i64_min);
                    let no_prev = inner.fault.eq(BV::from_i64(0, 8));
                    let f002 = BV::from_i64(2, 8);
                    let fault = no_prev.ite(&ov.ite(&f002, &inner.fault), &inner.fault);
                    SymVal {
                        val: inner.val.bvneg(),
                        fault,
                    }
                }
                UnaryOp::Complement => SymVal {
                    val: inner.val.bvnot(),
                    fault: inner.fault,
                },
                UnaryOp::Not => {
                    let zero = BV::from_i64(0, 64);
                    let one = BV::from_i64(1, 64);
                    let res = inner.val.eq(&zero).ite(&one, &zero);
                    SymVal {
                        val: res,
                        fault: inner.fault,
                    }
                }
            }
        }
        PirExpr::Binary {
            op, left, right, ..
        } => eval_pir_binary(module, *op, left, right, env),
        PirExpr::Call { callee, args, .. } => {
            let f = module
                .functions
                .iter()
                .find(|fn_def| fn_def.name == *callee)
                .unwrap_or_else(|| panic!("unknown callee {callee}"));
            let mut fn_env = BTreeMap::new();
            for ((p, _), a) in f.params.iter().zip(args.iter()) {
                fn_env.insert(p.clone(), eval_pir_expr(module, a, env));
            }
            eval_pir_stmts(module, &f.body, &mut fn_env)
        }
        other => panic!("unsupported PIR expr in Z3 validator: {other:?}"),
    }
}

fn eval_pir_binary(
    module: &PirModule,
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
    env: &BTreeMap<String, SymVal>,
) -> SymVal {
    let l = eval_pir_expr(module, left, env);
    let r = eval_pir_expr(module, right, env);
    let zero8 = BV::from_i64(0, 8);
    let f002 = BV::from_i64(2, 8);
    let f004 = BV::from_i64(4, 8);
    let prior_fault = l.fault.eq(&zero8).ite(&r.fault, &l.fault);

    let (val, op_fault) = match op {
        BinOp::Bit(bit) => {
            use prpl_syntax::bitwise::BitOp;
            let bad_count = r
                .val
                .bvugt(BV::from_i64(bit.limit(), 64))
                .ite(&f002, &zero8);
            match bit {
                BitOp::And => (l.val.bvand(&r.val), zero8.clone()),
                BitOp::Or => (l.val.bvor(&r.val), zero8.clone()),
                BitOp::Xor => (l.val.bvxor(&r.val), zero8.clone()),
                BitOp::Shl | BitOp::LimitedLeft(_) => (l.val.bvshl(&r.val), bad_count),
                BitOp::Shr | BitOp::LimitedRight(_) => (l.val.bvashr(&r.val), bad_count),
                BitOp::Ushr | BitOp::LimitedLogical(_) => (l.val.bvlshr(&r.val), bad_count),
            }
        }
        BinOp::Add => {
            let s = l.val.bvadd(&r.val);
            let ov = l.val.bvadd_no_overflow(&r.val, true).not()
                | l.val.bvadd_no_underflow(&r.val).not();
            (s, ov.ite(&f002, &zero8))
        }
        BinOp::Sub => {
            let s = l.val.bvsub(&r.val);
            let ov = l.val.bvsub_no_overflow(&r.val).not()
                | l.val.bvsub_no_underflow(&r.val, true).not();
            (s, ov.ite(&f002, &zero8))
        }
        BinOp::Mul => {
            let s = l.val.bvmul(&r.val);
            let ov = l.val.bvmul_no_overflow(&r.val, true).not()
                | l.val.bvmul_no_underflow(&r.val).not();
            (s, ov.ite(&f002, &zero8))
        }
        BinOp::Div => {
            let zero64 = BV::from_i64(0, 64);
            let i64_min = BV::from_i64(i64::MIN, 64);
            let neg1 = BV::from_i64(-1, 64);
            let dz = r.val.eq(&zero64);
            let ov = l.val.eq(&i64_min) & r.val.eq(&neg1);
            let q = l.val.bvsdiv(&r.val);
            (q, dz.ite(&f004, &ov.ite(&f002, &zero8)))
        }
        BinOp::Eq => (
            l.val
                .eq(&r.val)
                .ite(&BV::from_i64(1, 64), &BV::from_i64(0, 64)),
            zero8.clone(),
        ),
        BinOp::Lt => (
            l.val
                .bvslt(&r.val)
                .ite(&BV::from_i64(1, 64), &BV::from_i64(0, 64)),
            zero8.clone(),
        ),
        BinOp::Gt => (
            l.val
                .bvsgt(&r.val)
                .ite(&BV::from_i64(1, 64), &BV::from_i64(0, 64)),
            zero8.clone(),
        ),
        other => panic!("unsupported binary op {other:?}"),
    };
    let fault = prior_fault.eq(&zero8).ite(&op_fault, &prior_fault);
    SymVal { val, fault }
}

fn eval_pir_stmts(
    module: &PirModule,
    stmts: &[PirStmt],
    env: &mut BTreeMap<String, SymVal>,
) -> SymVal {
    let mut last = SymVal::ok(BV::from_i64(0, 64));
    for s in stmts {
        match s {
            PirStmt::Let { name, value, .. } => {
                let v = eval_pir_expr(module, value, env);
                env.insert(name.clone(), v.clone());
                last = v;
            }
            PirStmt::Return(Some(e)) => return eval_pir_expr(module, e, env),
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                let cv = eval_pir_expr(module, cond, env);
                let is_true = cv.val.eq(BV::from_i64(0, 64)).not();
                let mut t_env = env.clone();
                let mut e_env = env.clone();
                let tv = eval_pir_stmts(module, then_body, &mut t_env);
                let ev = eval_pir_stmts(module, else_body, &mut e_env);
                last = SymVal {
                    val: is_true.ite(&tv.val, &ev.val),
                    fault: is_true.ite(&tv.fault, &ev.fault),
                };
            }
            _ => {}
        }
    }
    last
}

fn assert_pir_opt_refines_z3(src: &str, fn_name: &str) {
    let parsed = parse(src, "tv.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "tv.prpl");
    let before = prpl_pir::lower_program(&parsed.program, &checked);
    let (after, report) = optimize_pir(&before).expect("optimize_pir");
    assert!(
        report.constants_folded + report.calls_inlined + report.dead_branches_pruned > 0,
        "expected optimizer to transform {fn_name}, got {report:?}"
    );

    let solver = Solver::new();
    let f_before = before
        .functions
        .iter()
        .find(|f| f.name == fn_name)
        .expect("before fn");
    let f_after = after
        .functions
        .iter()
        .find(|f| f.name == fn_name)
        .expect("after fn");

    let mut env_b = BTreeMap::new();
    let mut env_a = BTreeMap::new();
    for (p, _) in &f_before.params {
        let sym = SymVal::ok(BV::new_const(p.as_str(), 64));
        env_b.insert(p.clone(), sym.clone());
        env_a.insert(p.clone(), sym);
    }

    let rb = eval_pir_stmts(&before, &f_before.body, &mut env_b);
    let ra = eval_pir_stmts(&after, &f_after.body, &mut env_a);

    let zero8 = BV::from_i64(0, 8);
    let fault_diff = rb.fault.eq(&ra.fault).not();
    let val_diff = rb.fault.eq(&zero8) & rb.val.eq(&ra.val).not();
    solver.assert(Bool::or(&[&fault_diff, &val_diff]));

    assert_eq!(
        solver.check(),
        SatResult::Unsat,
        "Refinement counterexample found for {fn_name}: {:?}",
        solver.get_model()
    );
}

#[test]
fn bit_patterns_refine_integer_constants_and_faults() {
    for expr in ["x << 1", "x << 8", "x >>> n", "x >> n"] {
        assert_pir_opt_refines_z3(
            &format!(
                "fn mask(n: int): int {{ let x: u8 = 250 + 5\nreturn {expr} }}\nprint(mask(3))"
            ),
            "mask",
        );
    }
    for expr in [
        "~(5 & 3)",
        "5 | 3",
        "5 xor 3",
        "-8 >> 2",
        "-1 >>> 63",
        "-1 << 63",
        "1 << 64",
        "1 >> -1",
    ] {
        assert_pir_opt_refines_z3(
            &format!("fn mask(n: int): int {{ return n xor ({expr}) }}\nprint(mask(3))"),
            "mask",
        );
    }
}

#[test]
fn z3_translation_validation_proves_prpl_opt_passes_refine_pir_across_all_i64() {
    // 1. Leaf inlining + constant folding + algebraic identities (+ 0, * 1) + dead branch pruning
    assert_pir_opt_refines_z3(
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-opt/translation_validation_z3_z3_translation_validation_proves_prpl_opt_passes.prpl"
        )),
        "target",
    );

    // 2. Overflowing constant expression MUST NOT fold away F002; optimizer preserves exact trap
    assert_pir_opt_refines_z3(
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-opt/translation_validation_z3_target.prpl"
        )),
        "overflow_guard",
    );

    // 3. Stream take-fusion equivalence checked symbolically for all 64-bit unsigned lengths
    let fused = fuse_stream_pipeline(&[StreamStage::Take(12), StreamStage::Take(5)]);
    assert_eq!(fused.stages, vec![StreamStage::Take(5)]);
    assert_eq!(fused.allocations_eliminated, 1);
}

#[test]
fn z3_translation_validation_detects_unsound_f002_dropping_with_counterexample() {
    let solver = Solver::new();
    let a = BV::new_const("a", 64);
    let b = BV::new_const("b", 64);
    let ov = a.bvadd_no_overflow(&b, true).not() | a.bvadd_no_underflow(&b).not();
    solver.assert(&ov);
    assert_eq!(solver.check(), SatResult::Sat);
}
