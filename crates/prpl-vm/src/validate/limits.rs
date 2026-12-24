//! Compare inclusive bounds without losing low integer bits above 2^53.
use crate::value::Value;
use prpl_stdlib::unicode_scalar_len;
use prpl_syntax::ast::LimitBound;
use std::cmp::Ordering;

fn int_float(n: i64, f: f64) -> Ordering {
    // The Rust cast truncates toward zero and saturates outside the i128 range.
    // A saturated value is still strictly outside every i64 endpoint.
    #[allow(clippy::cast_possible_truncation)]
    let whole = f as i128;
    i128::from(n).cmp(&whole).then_with(|| {
        if f.fract() > 0.0 {
            Ordering::Less
        } else if f.fract() < 0.0 {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    })
}

fn less(left: &LimitBound, right: &LimitBound) -> bool {
    use LimitBound::{Float, Int};
    match (left, right) {
        (Int(a), Int(b)) => a < b,
        (Float(a), Float(b)) => a < b,
        (Int(n), Float(f)) => int_float(*n, *f).is_lt(),
        (Float(f), Int(n)) => int_float(*n, *f).is_gt(),
        _ => false,
    }
}

pub(super) fn contains(value: &Value, lo: Option<&LimitBound>, hi: Option<&LimitBound>) -> bool {
    let v = match value {
        Value::Int(n) => LimitBound::Int(*n),
        Value::List(xs) => LimitBound::Int(i64::try_from(xs.len()).unwrap_or(i64::MAX)),
        Value::InputList(xs) => LimitBound::Int(i64::try_from(xs.len()).unwrap_or(i64::MAX)),
        Value::FloatList(xs) => LimitBound::Int(i64::try_from(xs.len()).unwrap_or(i64::MAX)),
        Value::Float(f) if f.is_finite() => LimitBound::Float(*f),
        Value::Float(_) => return false,
        Value::Text(text) | Value::JsonText(text) => {
            LimitBound::Int(i64::try_from(unicode_scalar_len(text)).unwrap_or(i64::MAX))
        }
        _ => return true,
    };
    lo.is_none_or(|bound| !less(&v, bound)) && hi.is_none_or(|bound| !less(bound, &v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use LimitBound::{Float, Int};

    #[test]
    fn exact_endpoints_and_fractional_limits() {
        let boundary = Value::Float(9_007_199_254_740_992.0);
        let higher = Int(9_007_199_254_740_993);
        assert!(!contains(&boundary, Some(&higher), None));
        assert!(contains(&boundary, None, Some(&higher)));
        assert!(less(&Int(i64::MAX), &Float(9_223_372_036_854_775_808.0)));
        assert!(!less(&Int(i64::MIN), &Float(-9_223_372_036_854_775_808.0)));
        assert!(less(&Float(-0.2), &Int(0)));
        assert!(less(&Int(0), &Float(0.2)));
        for f in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(!contains(&Value::Float(f), Some(&Int(0)), None));
        }
    }
}
