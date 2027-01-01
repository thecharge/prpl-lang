use super::*;
use PirExpr::Int;
use prpl_types::Ty;

fn known(name: &str) -> PirExpr {
    PirExpr::Var(name.to_owned(), Ty::Int)
}
fn bit(method: &str, a: PirExpr, b: PirExpr) -> Option<(i64, i64)> {
    let intervals = BTreeMap::from([("range".to_owned(), (0, 5))]);
    method_bounds(&known("bits"), method, &[a, b], &intervals)
}

#[test]
fn zero_and_negative_masks_are_checked_on_both_sides() {
    for (mask, expected) in [(0, Some((0, 0))), (-1, None), (3, Some((0, 3)))] {
        assert_eq!(bit("and", Int(mask), known("range")), expected);
        assert_eq!(bit("and", known("range"), Int(mask)), expected);
    }
}

#[test]
fn extreme_shifts_and_missing_ranges() {
    assert_eq!(bit("shr", known("unknown"), Int(63)), Some((0, 1)));
    assert_eq!(bit("shr", known("range"), Int(63)), Some((0, 0)));
    assert_eq!(bit("shr", known("range"), Int(64)), None);
    assert_eq!(bit("shl", Int(1), Int(62)), Some((1 << 62, 1 << 62)));
    assert_eq!(bit("shl", Int(0), Int(63)), None);
    assert_eq!(bit("shl", known("unknown"), Int(1)), None);
    assert_eq!(bit("shl", known("range"), Int(62)), None);
    assert_eq!(bit("shl", known("range"), Int(1)), Some((0, 10)));
}

#[test]
fn reject_missing_operands_and_overflow() {
    for operation in ["or", "wrap_add"] {
        assert_eq!(bit(operation, known("unknown"), Int(0)), None);
        assert_eq!(bit(operation, Int(0), known("unknown")), None);
    }
    assert_eq!(bit("or", Int(1), Int(-1)), None);
    assert_eq!(bit("or", Int(1), Int(2)), Some((0, 3)));
    assert_eq!(bit("wrap_add", Int(i64::MAX), Int(1)), None);
    assert_eq!(bit("wrap_add", Int(i64::MAX), known("range")), None);
    assert_eq!(
        bit("wrap_add", Int(i64::MAX), Int(0)),
        Some((i64::MAX, i64::MAX))
    );
}

#[test]
fn reject_unknown_and_overflowing_arithmetic() {
    let b = BTreeMap::from([("range".to_owned(), (0, 5))]);
    for op in [BinOp::Add, BinOp::Sub] {
        assert_eq!(binary_bounds(op, &known("unknown"), &Int(1), &b), None);
        assert_eq!(binary_bounds(op, &Int(1), &known("unknown"), &b), None);
        assert_eq!(
            binary_bounds(op, &Int(i64::MAX), &Int(i64::MIN), &b),
            if op == BinOp::Add {
                Some((-1, -1))
            } else {
                None
            }
        );
    }
    assert_eq!(binary_bounds(BinOp::Add, &Int(i64::MAX), &Int(1), &b), None);
    assert_eq!(
        binary_bounds(BinOp::Add, &Int(i64::MAX), &known("range"), &b),
        None
    );
    assert_eq!(
        binary_bounds(BinOp::Sub, &Int(i64::MIN), &known("range"), &b),
        None
    );
    assert_eq!(
        binary_bounds(BinOp::Sub, &known("range"), &Int(-i64::MAX), &b),
        None
    );
    let call = PirExpr::Call {
        callee: "div".into(),
        args: vec![known("unknown"), Int(1)],
        ret_ty: Ty::Int,
        line: 1,
    };
    assert_eq!(expr_bounds(&call, &b), None);
}

#[test]
fn range_len_target_recognizes_list_len_call_and_method_forms() {
    assert_eq!(range_len_target(&PirExpr::ListLen("xs".into())), Some("xs"));
    let var_xs = PirExpr::Var("xs".into(), Ty::Unknown);
    assert_eq!(
        range_len_target(&PirExpr::Call {
            callee: "len".into(),
            args: vec![var_xs.clone()],
            ret_ty: Ty::Int,
            line: 1,
        }),
        Some("xs")
    );
    assert_eq!(
        range_len_target(&PirExpr::Call {
            callee: "len".into(),
            args: vec![PirExpr::Int(1)],
            ret_ty: Ty::Int,
            line: 1,
        }),
        None
    );
    assert_eq!(
        range_len_target(&PirExpr::Call {
            callee: "other".into(),
            args: vec![var_xs.clone()],
            ret_ty: Ty::Int,
            line: 1,
        }),
        None
    );
    assert_eq!(
        range_len_target(&PirExpr::MethodCall {
            receiver: Box::new(var_xs.clone()),
            method: "len".into(),
            args: vec![],
            ret_ty: Ty::Int,
            line: 1,
        }),
        Some("xs")
    );
    assert_eq!(
        range_len_target(&PirExpr::MethodCall {
            receiver: Box::new(var_xs),
            method: "len".into(),
            args: vec![PirExpr::Int(0)],
            ret_ty: Ty::Int,
            line: 1,
        }),
        None
    );
    assert_eq!(
        range_len_target(&PirExpr::MethodCall {
            receiver: Box::new(PirExpr::Int(0)),
            method: "len".into(),
            args: vec![],
            ret_ty: Ty::Int,
            line: 1,
        }),
        None
    );
    assert_eq!(range_len_target(&PirExpr::Int(5)), None);
}
