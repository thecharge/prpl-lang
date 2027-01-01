//! Mutation-killing unit tests for `prpl_opt::egraph`.

use prpl_opt::{saturate_int_expr, saturate_int_expr_with_ranges};
use prpl_pir::PirExpr;
use prpl_syntax::ast::{BinOp, UnaryOp};
use prpl_types::Ty;
use std::collections::BTreeMap;

fn var_i(name: &str) -> PirExpr {
    PirExpr::Var(name.to_string(), Ty::Int)
}

fn bin_i(op: BinOp, left: PirExpr, right: PirExpr) -> PirExpr {
    PirExpr::Binary {
        op,
        left: Box::new(left),
        right: Box::new(right),
        ty: Ty::Int,
        line: 1,
    }
}

fn neg_i(inner: PirExpr) -> PirExpr {
    PirExpr::Unary {
        line: 1,
        op: UnaryOp::Neg,
        expr: Box::new(inner),
    }
}

fn assert_expr_eq(actual: Option<&PirExpr>, expected: &PirExpr) {
    assert_eq!(format!("{actual:?}"), format!("{:?}", Some(expected)));
}

fn assert_expr_ne(actual: Option<&PirExpr>, unexpected: &PirExpr) {
    assert_ne!(format!("{actual:?}"), format!("{:?}", Some(unexpected)));
}

#[test]
fn neg_const_folding_and_i64_min_overflow_guard() {
    assert_expr_eq(
        saturate_int_expr(&neg_i(PirExpr::Int(5))).as_ref(),
        &PirExpr::Int(-5),
    );

    let neg_min = neg_i(PirExpr::Int(i64::MIN));
    assert_expr_eq(saturate_int_expr(&neg_min).as_ref(), &neg_min);

    let mut ranges = BTreeMap::new();
    ranges.insert("x".to_string(), (1, 5));
    let sub_neg = bin_i(BinOp::Sub, neg_i(var_i("x")), neg_i(var_i("x")));
    assert_expr_eq(
        saturate_int_expr_with_ranges(&sub_neg, &ranges).as_ref(),
        &PirExpr::Int(0),
    );

    let mut min_ranges = BTreeMap::new();
    min_ranges.insert("x".to_string(), (i64::MIN, 0));
    let sub_min = bin_i(BinOp::Sub, neg_i(var_i("x")), neg_i(var_i("x")));
    assert_expr_ne(
        saturate_int_expr_with_ranges(&sub_min, &min_ranges).as_ref(),
        &PirExpr::Int(0),
    );
}

#[test]
fn rem_zero_non_power_of_two_and_non_positive_modulus_guards() {
    let mut ranges = BTreeMap::new();
    ranges.insert("x".to_string(), (0, 100));

    let div_zero = bin_i(BinOp::Rem, PirExpr::Int(10), PirExpr::Int(0));
    assert_expr_eq(saturate_int_expr(&div_zero).as_ref(), &div_zero);

    let rem_zero = bin_i(BinOp::Rem, var_i("x"), PirExpr::Int(0));
    assert_expr_eq(
        saturate_int_expr_with_ranges(&rem_zero, &ranges).as_ref(),
        &rem_zero,
    );

    let rem_neg = bin_i(BinOp::Rem, var_i("x"), PirExpr::Int(-4));
    assert_expr_eq(
        saturate_int_expr_with_ranges(&rem_neg, &ranges).as_ref(),
        &rem_neg,
    );

    let rem_six = bin_i(BinOp::Rem, var_i("x"), PirExpr::Int(6));
    assert_expr_eq(
        saturate_int_expr_with_ranges(&rem_six, &ranges).as_ref(),
        &rem_six,
    );

    let rem_eight = bin_i(BinOp::Rem, var_i("x"), PirExpr::Int(8));
    assert_expr_eq(
        saturate_int_expr_with_ranges(&rem_eight, &ranges).as_ref(),
        &PirExpr::Call {
            callee: "bits.and".to_string(),
            args: vec![var_i("x"), PirExpr::Int(7)],
            ret_ty: Ty::Int,
            line: 1,
        },
    );
}

#[test]
fn trap_free_add_and_mul_by_zero_and_range_overflow_guards() {
    let m_left = bin_i(BinOp::Mul, PirExpr::Int(0), var_i("x"));
    assert_expr_eq(
        saturate_int_expr(&bin_i(BinOp::Sub, m_left.clone(), m_left)).as_ref(),
        &PirExpr::Int(0),
    );
    let m_right = bin_i(BinOp::Mul, var_i("x"), PirExpr::Int(0));
    assert_expr_eq(
        saturate_int_expr(&bin_i(BinOp::Sub, m_right.clone(), m_right)).as_ref(),
        &PirExpr::Int(0),
    );

    let mut safe_ranges = BTreeMap::new();
    safe_ranges.insert("x".to_string(), (0, 10));
    safe_ranges.insert("y".to_string(), (0, 10));
    let safe_add = bin_i(BinOp::Add, var_i("x"), var_i("y"));
    assert_expr_eq(
        saturate_int_expr_with_ranges(&bin_i(BinOp::Sub, safe_add.clone(), safe_add), &safe_ranges)
            .as_ref(),
        &PirExpr::Int(0),
    );

    let mut hi_ovf = BTreeMap::new();
    hi_ovf.insert("x".to_string(), (0, i64::MAX));
    hi_ovf.insert("y".to_string(), (1, 1));
    let hi_add = bin_i(BinOp::Add, var_i("x"), var_i("y"));
    assert_expr_ne(
        saturate_int_expr_with_ranges(&bin_i(BinOp::Sub, hi_add.clone(), hi_add), &hi_ovf).as_ref(),
        &PirExpr::Int(0),
    );

    let mut lo_ovf = BTreeMap::new();
    lo_ovf.insert("x".to_string(), (i64::MIN, 0));
    lo_ovf.insert("y".to_string(), (-1, -1));
    let lo_add = bin_i(BinOp::Add, var_i("x"), var_i("y"));
    assert_expr_ne(
        saturate_int_expr_with_ranges(&bin_i(BinOp::Sub, lo_add.clone(), lo_add), &lo_ovf).as_ref(),
        &PirExpr::Int(0),
    );

    let mut bad_range = BTreeMap::new();
    bad_range.insert("x".to_string(), (10, 0));
    let rem_bad = bin_i(BinOp::Rem, var_i("x"), PirExpr::Int(4));
    assert_expr_eq(
        saturate_int_expr_with_ranges(&rem_bad, &bad_range).as_ref(),
        &rem_bad,
    );
}
