//! Run the VM scalar dispatch with exact IEEE inputs from the independent MPFR fixture.
use crate::value::Value;
use prpl_stdlib::math;
use std::collections::BTreeSet;

fn number(bits: &str) -> f64 {
    if bits.len() == 8 {
        f64::from(f32::from_bits(u32::from_str_radix(bits, 16).unwrap()))
    } else {
        f64::from_bits(u64::from_str_radix(bits, 16).unwrap())
    }
}

fn agrees(actual: f64, expected: f64, single: bool, budget: u64) -> bool {
    if expected.is_nan() {
        return actual.is_nan();
    }
    if actual.to_bits() == expected.to_bits() {
        return true;
    }
    if !actual.is_finite()
        || !expected.is_finite()
        || actual == 0.0
        || expected == 0.0
        || actual.is_sign_negative() != expected.is_sign_negative()
    {
        return false;
    }
    if single {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "Compare adjacent binary32 values"
        )]
        let (a, b) = (actual as f32, expected as f32);
        return f64::from(a).to_bits() == actual.to_bits()
            && u64::from(a.to_bits().abs_diff(b.to_bits())) <= budget;
    }
    actual.to_bits().abs_diff(expected.to_bits()) <= budget
}

#[test]
fn scalar_math_reference() {
    let mut failures = Vec::new();
    let mut methods = BTreeSet::new();
    for row in include_str!("../../../../tests/language/math/scalar.txt").lines() {
        let fields: Vec<_> = row.split_whitespace().collect();
        let method = if fields[1] == "32" {
            format!("{}_f32", fields[0])
        } else {
            fields[0].to_owned()
        };
        let (op, single) = math::lookup(&method).unwrap();
        let mut args = Vec::new();
        assert_eq!(fields.len(), 5 + op.arity());
        for (i, bits) in fields[5..].iter().enumerate() {
            args.push(if i == 1 && op.name == "ldexp" {
                Value::Int(number(bits).to_string().parse::<i64>().unwrap())
            } else {
                Value::Float(number(bits))
            });
        }
        let result =
            super::pure_calls::eval_std_pure_call("math", &method, &args).expect("VM dispatch");
        methods.insert(method);
        let (actual, power) = match result {
            Value::Float(value) => (value, 0),
            Value::Record(rec) => {
                let (Value::Float(fraction), Value::Int(exponent)) =
                    (&rec["fraction"], &rec["exponent"])
                else {
                    panic!("invalid decomposition")
                };
                (*fraction, *exponent)
            }
            other => panic!("unexpected result {other:?}"),
        };
        let expected = number(fields[3]);
        let budget = fields[2].parse::<u64>().unwrap();
        if !agrees(actual, expected, single, budget) || power != fields[4].parse::<i64>().unwrap() {
            failures.push(format!(
                "{row}: got {actual:?} {power:?} expected {expected:?}"
            ));
        }
    }
    assert_eq!(methods.len(), math::NAMES.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
