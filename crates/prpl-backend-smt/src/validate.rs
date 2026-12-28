//! Alive2-style SMT Translation Validation and `@verify(pre, post)` Contract Proofs (`46.13`, `46.14`).
//!
//! Verifies that `(before, after)` PIR function pairs refine each other across all
//! $2^{64}$ bitvector inputs (including exact PRPL `F002` overflow semantics), and
//! discharges `@verify(pre, post)` Hoare obligations via vendored Z3.

use prpl_check::Ty;
use prpl_pir::{PirExpr, PirFn, PirStmt};
use prpl_syntax::ast::{BinOp, UnaryOp};
use std::collections::BTreeMap;
use z3::ast::{Ast, BV, Bool};
use z3::{SatResult, Solver};

const BITS: u32 = 64;

/// Result of Alive2-style SMT refinement check or `@verify(pre, post)` proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationResult {
    /// Mathematically proven across all $2^{64}$ inputs.
    Proven,
    /// Concrete counterexample input assignments that violate refinement or contract.
    Counterexample(BTreeMap<String, i64>),
    /// Function contains constructs outside the scalar bitvector fragment.
    Unsupported(String),
}

/// Alive2-style translation validation: prove `after` refines `before` for all 64-bit inputs.
///
/// Refinement requires: whenever `before` is defined (no `F002` overflow), `after` must also
/// be defined and produce the exact same 64-bit result.
#[must_use]
pub fn validate_fn_refinement(before: &PirFn, after: &PirFn) -> ValidationResult {
    if before.params != after.params {
        return ValidationResult::Unsupported("parameter signatures differ".to_owned());
    }
    let mut env = BTreeMap::new();
    for (name, ty) in &before.params {
        if *ty != Ty::Int {
            return ValidationResult::Unsupported(format!("non-int parameter '{name}'"));
        }
        env.insert(name.clone(), BV::new_const(name.as_str(), BITS));
    }
    let Ok((b_val, b_ok)) = eval_fn_bv(&before.body, &env) else {
        return ValidationResult::Unsupported("before body outside BV64 fragment".to_owned());
    };
    let Ok((a_val, a_ok)) = eval_fn_bv(&after.body, &env) else {
        return ValidationResult::Unsupported("after body outside BV64 fragment".to_owned());
    };

    let solver = Solver::new();
    // Violates refinement iff: before is defined AND (after faults OR after != before).
    let mismatch = Bool::and(&[&b_ok, &Bool::or(&[&a_ok.not(), &b_val.eq(&a_val).not()])]);
    solver.assert(&mismatch);
    match solver.check() {
        SatResult::Unsat => ValidationResult::Proven,
        SatResult::Sat => ValidationResult::Counterexample(extract_ce(&solver, &env)),
        SatResult::Unknown => ValidationResult::Unsupported("Z3 returned unknown".to_owned()),
    }
}

/// Verify all `@verify(pre, post)` Hoare contracts attached to `func` (`46.14`).
#[must_use]
pub fn verify_fn_contracts(func: &PirFn) -> Vec<ValidationResult> {
    if func.markers.verify_contracts.is_empty() {
        return Vec::new();
    }
    let mut env = BTreeMap::new();
    for (name, ty) in &func.params {
        if *ty != Ty::Int {
            return vec![ValidationResult::Unsupported(format!(
                "non-int parameter '{name}'"
            ))];
        }
        env.insert(name.clone(), BV::new_const(name.as_str(), BITS));
    }
    let Ok((ret_val, ret_ok)) = eval_fn_bv(&func.body, &env) else {
        return vec![ValidationResult::Unsupported(
            "function body outside BV64 fragment".to_owned(),
        )];
    };
    let mut post_env = env.clone();
    post_env.insert("result".to_owned(), ret_val);

    func.markers
        .verify_contracts
        .iter()
        .map(|(pre, post)| check_one_contract(pre, post, &env, &post_env, &ret_ok))
        .collect()
}

fn check_one_contract(
    pre: &PirExpr,
    post: &PirExpr,
    env: &BTreeMap<String, BV>,
    post_env: &BTreeMap<String, BV>,
    ret_ok: &Bool,
) -> ValidationResult {
    let Ok(pre_b) = eval_bool(pre, env) else {
        return ValidationResult::Unsupported("unsupported precondition".to_owned());
    };
    let Ok(post_b) = eval_bool(post, post_env) else {
        return ValidationResult::Unsupported("unsupported postcondition".to_owned());
    };
    let solver = Solver::new();
    // Fails if pre holds AND (function overflows OR post fails).
    let violation = Bool::and(&[&pre_b, &Bool::or(&[&ret_ok.not(), &post_b.not()])]);
    solver.assert(&pre_b);
    if solver.check() != SatResult::Sat {
        return ValidationResult::Unsupported("precondition has no confirmed witness".to_owned());
    }
    solver.assert(&violation);
    match solver.check() {
        SatResult::Unsat => ValidationResult::Proven,
        SatResult::Sat => ValidationResult::Counterexample(extract_ce(&solver, env)),
        SatResult::Unknown => ValidationResult::Unsupported("Z3 returned unknown".to_owned()),
    }
}

fn eval_fn_bv(stmts: &[PirStmt], init: &BTreeMap<String, BV>) -> Result<(BV, Bool), ()> {
    let mut env = init.clone();
    let mut ok = Bool::from_bool(true);
    for stmt in stmts {
        match stmt {
            PirStmt::Let { name, value, .. } => {
                let (v, vok) = eval_bv(value, &env)?;
                ok = Bool::and(&[&ok, &vok]);
                env.insert(name.clone(), v);
            }
            PirStmt::Return(Some(expr)) => {
                let (v, vok) = eval_bv(expr, &env)?;
                return Ok((v, Bool::and(&[&ok, &vok])));
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                let c = eval_bool(cond, &env)?;
                let (tv, tok) = eval_fn_bv(then_body, &env)?;
                let (ev, eok) = eval_fn_bv(else_body, &env)?;
                return Ok((c.ite(&tv, &ev), Bool::and(&[&ok, &c.ite(&tok, &eok)])));
            }
            _ => return Err(()),
        }
    }
    Err(())
}

fn eval_bv(expr: &PirExpr, env: &BTreeMap<String, BV>) -> Result<(BV, Bool), ()> {
    match expr {
        PirExpr::Int(n) => Ok((BV::from_i64(*n, BITS), Bool::from_bool(true))),
        PirExpr::Var(name, _) => Ok((env.get(name).ok_or(())?.clone(), Bool::from_bool(true))),
        PirExpr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
            ..
        } => {
            let (v, ok) = eval_bv(inner, env)?;
            let min_val = BV::from_i64(i64::MIN, BITS);
            let no_ovf = v.eq(&min_val).not();
            Ok((v.bvneg(), Bool::and(&[&ok, &no_ovf])))
        }
        PirExpr::Binary {
            op, left, right, ..
        } => eval_binary_bv(*op, left, right, env),
        PirExpr::Call { callee, args, .. } if callee == "div" && args.len() == 2 => {
            eval_binary_bv(BinOp::Div, &args[0], &args[1], env)
        }
        _ => Err(()),
    }
}

fn eval_binary_bv(
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
    env: &BTreeMap<String, BV>,
) -> Result<(BV, Bool), ()> {
    let (l, lok) = eval_bv(left, env)?;
    let (r, rok) = eval_bv(right, env)?;
    let both = Bool::and(&[&lok, &rok]);
    match op {
        BinOp::Add => {
            let no_ovf = Bool::and(&[&l.bvadd_no_overflow(&r, true), &l.bvadd_no_underflow(&r)]);
            Ok((l.bvadd(&r), Bool::and(&[&both, &no_ovf])))
        }
        BinOp::Sub => {
            let no_ovf = Bool::and(&[&l.bvsub_no_overflow(&r), &l.bvsub_no_underflow(&r, true)]);
            Ok((l.bvsub(&r), Bool::and(&[&both, &no_ovf])))
        }
        BinOp::Mul => {
            let no_ovf = Bool::and(&[&l.bvmul_no_overflow(&r, true), &l.bvmul_no_underflow(&r)]);
            Ok((l.bvmul(&r), Bool::and(&[&both, &no_ovf])))
        }
        BinOp::Div | BinOp::Rem => {
            let zero = BV::from_i64(0, BITS);
            let neg_one = BV::from_i64(-1, BITS);
            let min_val = BV::from_i64(i64::MIN, BITS);
            let non_zero = r.eq(&zero).not();
            let no_min_ovf = Bool::and(&[&l.eq(&min_val), &r.eq(&neg_one)]).not();
            let ok = Bool::and(&[&both, &non_zero, &no_min_ovf]);
            let val = if op == BinOp::Div {
                l.bvsdiv(&r)
            } else {
                l.bvsrem(&r)
            };
            Ok((val, ok))
        }
        _ => Err(()),
    }
}

fn eval_bool(expr: &PirExpr, env: &BTreeMap<String, BV>) -> Result<Bool, ()> {
    match expr {
        PirExpr::Bool(b) => Ok(Bool::from_bool(*b)),
        PirExpr::Binary {
            op, left, right, ..
        } => match op {
            BinOp::And => Ok(Bool::and(&[
                &eval_bool(left, env)?,
                &eval_bool(right, env)?,
            ])),
            BinOp::Or => Ok(Bool::or(&[&eval_bool(left, env)?, &eval_bool(right, env)?])),
            _ => eval_cmp_bv(*op, left, right, env),
        },
        _ => Err(()),
    }
}

fn eval_cmp_bv(
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
    env: &BTreeMap<String, BV>,
) -> Result<Bool, ()> {
    let (l, l_ok) = eval_bv(left, env)?;
    let (r, r_ok) = eval_bv(right, env)?;
    // A wrapping predicate cannot establish an obligation for checked arithmetic.
    if l_ok.simplify().as_bool() != Some(true) || r_ok.simplify().as_bool() != Some(true) {
        return Err(());
    }
    Ok(match op {
        BinOp::Eq => l.eq(&r),
        BinOp::Ne => l.eq(&r).not(),
        BinOp::Lt => l.bvslt(&r),
        BinOp::Le => l.bvsle(&r),
        BinOp::Gt => l.bvsgt(&r),
        BinOp::Ge => l.bvsge(&r),
        _ => return Err(()),
    })
}

fn extract_ce(solver: &Solver, env: &BTreeMap<String, BV>) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    if let Some(model) = solver.get_model() {
        for (name, bv) in env {
            if let Some(val) = model.eval(bv, true).and_then(|v| v.as_i64()) {
                out.insert(name.clone(), val);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_pir::lower_program;
    use prpl_syntax::parse;

    #[test]
    fn alive2_proves_valid_refinement_and_rejects_broken_pass() {
        let src_before = "fn f(x: int): int { return (x + 0) * 1 }\n";
        let src_good = "fn f(x: int): int { return x }\n";
        let src_bad = "fn f(x: int): int { return x + 1 }\n";
        let lower = |s: &str| {
            let p = parse(s, "tv.prpl").program;
            let c = prpl_check::check_program(&p, "tv.prpl");
            lower_program(&p, &c)
                .functions
                .into_iter()
                .next()
                .expect("fn")
        };
        let b = lower(src_before);
        let g = lower(src_good);
        let bad = lower(src_bad);
        assert_eq!(validate_fn_refinement(&b, &g), ValidationResult::Proven);
        assert!(matches!(
            validate_fn_refinement(&b, &bad),
            ValidationResult::Counterexample(_)
        ));
    }

    #[test]
    fn verify_marker_proves_valid_contract_and_refutes_invalid() {
        let good =
            "@verify(x >= 0 && x <= 1000, result >= x)\nfn inc(x: int): int { return x + 1 }\n";
        let bad =
            "@verify(x >= 0 && x <= 1000, result < x)\nfn inc(x: int): int { return x + 1 }\n";
        let lower = |s: &str| {
            let p = parse(s, "vc.prpl").program;
            let c = prpl_check::check_program(&p, "vc.prpl");
            lower_program(&p, &c)
                .functions
                .into_iter()
                .next()
                .expect("fn")
        };
        assert_eq!(
            verify_fn_contracts(&lower(good)),
            vec![ValidationResult::Proven]
        );
        assert!(matches!(
            verify_fn_contracts(&lower(bad)).as_slice(),
            [ValidationResult::Counterexample(_)]
        ));
    }

    #[test]
    fn div_call_refines_binop_div_and_distinguishes_rem() {
        let lower = |src: &str| {
            let parsed = prpl_syntax::parse(src, "div_test.prpl");
            let checked = prpl_check::check_program(&parsed.program, "div_test.prpl");
            prpl_pir::lower_program(&parsed.program, &checked)
                .functions
                .into_iter()
                .next()
                .expect("fn")
        };
        let div_call = lower("fn f(a: int, b: int): int { return div(a, b) }\n");
        let bin_div = lower("fn f(a: int, b: int): int { return a / b }\n");
        let bin_rem = lower("fn f(a: int, b: int): int { return a % b }\n");
        let other = lower("fn f(a: int, b: int): int { return abs(a) }\n");
        let mut bad_div_arity = div_call.clone();
        bad_div_arity.body = vec![PirStmt::Return(Some(PirExpr::Call {
            callee: "div".to_owned(),
            args: vec![PirExpr::Var("a".to_owned(), Ty::Int)],
            ret_ty: Ty::Int,
            line: 1,
        }))];
        assert_eq!(
            validate_fn_refinement(&div_call, &bin_div),
            ValidationResult::Proven
        );
        assert!(matches!(
            validate_fn_refinement(&div_call, &bin_rem),
            ValidationResult::Counterexample(_)
        ));
        assert!(matches!(
            validate_fn_refinement(&other, &bin_div),
            ValidationResult::Unsupported(_)
        ));
        assert!(matches!(
            validate_fn_refinement(&bad_div_arity, &bin_div),
            ValidationResult::Unsupported(_)
        ));
    }
}
