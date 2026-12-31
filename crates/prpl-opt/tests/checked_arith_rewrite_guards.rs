//! Regression tests for Annex H checked-arithmetic e-graph rewrite guards (`Task 16.13`).
//!
//! Guards the three SAT counterexamples (`S07`, `S08`, `S10`):
//! - `S08`: `-(-x) -> x` requires proven `x > i64::MIN` (protects `-(-INT64_MIN)` `F002` trap).
//! - `S10`: `(x + 1) - (x + 1) -> 0` requires proven trap-free subexpression (protects `INT64_MAX + 1`).
//! - `S07`: `x % 2^k -> bits.and(x, 2^k - 1)` requires proven `x >= 0` (protects negative `x`).

use prpl_check::Ty;
use prpl_opt::{saturate_int_expr, saturate_int_expr_with_ranges};
use prpl_pir::PirExpr;
use prpl_syntax::ast::{BinOp, UnaryOp};
use std::collections::BTreeMap;

fn var(name: &str) -> PirExpr {
    PirExpr::Var(name.to_owned(), Ty::Int)
}

fn neg(expr: PirExpr) -> PirExpr {
    PirExpr::Unary {
        op: UnaryOp::Neg,
        expr: Box::new(expr),
        line: 1,
    }
}

fn bin(op: BinOp, left: PirExpr, right: PirExpr) -> PirExpr {
    PirExpr::Binary {
        op,
        left: Box::new(left),
        right: Box::new(right),
        ty: Ty::Int,
        line: 1,
    }
}

#[test]
fn checked_arith_rewrite_guards_s08_double_negation() {
    // Unguarded `-(-x)` MUST NOT rewrite to `x` because `x = i64::MIN` traps F002.
    let unguarded = neg(neg(var("x")));
    let opt = saturate_int_expr(&unguarded).expect("saturated");
    assert!(
        !matches!(opt, PirExpr::Var(ref n, _) if n == "x"),
        "S08 violation: unguarded -(-x) collapsed to x: {opt:?}"
    );

    // Constant `-(-i64::MIN)` MUST NOT fold to `i64::MIN`.
    let min_expr = neg(neg(PirExpr::Int(i64::MIN)));
    let min_opt = saturate_int_expr(&min_expr).expect("saturated");
    assert!(
        !matches!(min_opt, PirExpr::Int(i64::MIN)),
        "S08 violation: -(-i64::MIN) folded without trapping: {min_opt:?}"
    );

    // With proven range `x in [i64::MIN + 1, i64::MAX]`, `-(-x) -> x` IS sound.
    let mut proved = BTreeMap::new();
    proved.insert("x".to_owned(), (i64::MIN + 1, i64::MAX));
    let proved_opt = saturate_int_expr_with_ranges(&unguarded, &proved).expect("saturated");
    assert!(
        matches!(proved_opt, PirExpr::Var(ref n, _) if n == "x"),
        "expected proven -(-x) to simplify to x, got {proved_opt:?}"
    );

    // Range that still includes `i64::MIN` MUST remain rejected.
    let mut includes_min = BTreeMap::new();
    includes_min.insert("x".to_owned(), (i64::MIN, 10));
    let rejected = saturate_int_expr_with_ranges(&unguarded, &includes_min).expect("saturated");
    assert!(
        !matches!(rejected, PirExpr::Var(ref n, _) if n == "x"),
        "S08 violation: range containing i64::MIN allowed -(-x) -> x: {rejected:?}"
    );
}

#[test]
fn checked_arith_rewrite_guards_s10_subexpression_trap() {
    // Unguarded `(x + 1) - (x + 1)` MUST NOT rewrite to `0` because `x = i64::MAX` traps F002.
    let add_one = bin(BinOp::Add, var("x"), PirExpr::Int(1));
    let unguarded = bin(BinOp::Sub, add_one.clone(), add_one.clone());
    let opt = saturate_int_expr(&unguarded).expect("saturated");
    assert!(
        !matches!(opt, PirExpr::Int(0)),
        "S10 violation: unguarded (x + 1) - (x + 1) collapsed to 0: {opt:?}"
    );

    // Constant `(i64::MAX + 1) - (i64::MAX + 1)` MUST NOT collapse to `0`.
    let ov_add = bin(BinOp::Add, PirExpr::Int(i64::MAX), PirExpr::Int(1));
    let ov_sub = bin(BinOp::Sub, ov_add.clone(), ov_add);
    let ov_opt = saturate_int_expr(&ov_sub).expect("saturated");
    assert!(
        !matches!(ov_opt, PirExpr::Int(0)),
        "S10 violation: (i64::MAX + 1) - (i64::MAX + 1) collapsed to 0: {ov_opt:?}"
    );

    // With proven range `x in [0, i64::MAX - 1]`, `x + 1` cannot overflow, so rewrite IS sound.
    let mut proved = BTreeMap::new();
    proved.insert("x".to_owned(), (0, i64::MAX - 1));
    let proved_opt = saturate_int_expr_with_ranges(&unguarded, &proved).expect("saturated");
    assert!(
        matches!(proved_opt, PirExpr::Int(0)),
        "expected proven trap-free (x + 1) - (x + 1) -> 0, got {proved_opt:?}"
    );

    // Pure trap-free `x - x` ALWAYS safely rewrites to `0`.
    let pure_sub = bin(BinOp::Sub, var("x"), var("x"));
    let pure_opt = saturate_int_expr(&pure_sub).expect("saturated");
    assert!(matches!(pure_opt, PirExpr::Int(0)));
}

#[test]
fn checked_arith_rewrite_guards_s07_signed_rem_to_mask() {
    // Unguarded `x % 8` MUST NOT rewrite to `bits.and(x, 7)` because `(-1) % 8 == -1 != 7`.
    let rem_expr = bin(BinOp::Rem, var("x"), PirExpr::Int(8));
    let opt = saturate_int_expr(&rem_expr).expect("saturated");
    assert!(
        !matches!(opt, PirExpr::Call { ref callee, .. } if callee == "bits.and"),
        "S07 violation: unguarded x % 8 rewrote to bits.and: {opt:?}"
    );

    // Negative range `x in [-1, 100]` MUST NOT rewrite to `bits.and(x, 7)`.
    let mut neg_range = BTreeMap::new();
    neg_range.insert("x".to_owned(), (-1, 100));
    let neg_opt = saturate_int_expr_with_ranges(&rem_expr, &neg_range).expect("saturated");
    assert!(
        !matches!(neg_opt, PirExpr::Call { ref callee, .. } if callee == "bits.and"),
        "S07 violation: negative-capable x % 8 rewrote to bits.and: {neg_opt:?}"
    );

    // Constant `(-1) % 8` folds to `-1`, NEVER `7`.
    let neg_const = bin(BinOp::Rem, PirExpr::Int(-1), PirExpr::Int(8));
    let neg_const_opt = saturate_int_expr(&neg_const).expect("saturated");
    assert!(
        matches!(neg_const_opt, PirExpr::Int(-1)),
        "expected (-1) % 8 == -1, got {neg_const_opt:?}"
    );

    // Proven nonnegative `x in [0, 1000]` safely rewrites `x % 8 -> bits.and(x, 7)`.
    let mut nonneg = BTreeMap::new();
    nonneg.insert("x".to_owned(), (0, 1000));
    let proved_opt = saturate_int_expr_with_ranges(&rem_expr, &nonneg).expect("saturated");
    assert!(
        matches!(
            proved_opt,
            PirExpr::Call {
                ref callee,
                ref args,
                ..
            } if callee == "bits.and" && matches!(args.as_slice(), [PirExpr::Var(n, _), PirExpr::Int(7)] if n == "x")
        ),
        "expected proven nonnegative x % 8 -> bits.and(x, 7), got {proved_opt:?}"
    );
}
