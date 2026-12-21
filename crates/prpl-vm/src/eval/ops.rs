//! Binary operators, physical quantities, array broadcasting, and value conversions.

use super::Control;
use crate::value::{Value, VmFault};
use indexmap::IndexMap;
use prpl_syntax::ast::BinOp;
use std::collections::BTreeMap;

pub(super) fn make_float_value(value: f64, unit: Option<&str>) -> Value {
    if let Some(u) = unit {
        let dims = parse_unit_dims(u);
        Value::Quantity(value, dims)
    } else {
        Value::Float(value)
    }
}

fn parse_unit_dims(unit: &str) -> BTreeMap<String, i32> {
    let mut dims = BTreeMap::new();
    let (num, den) = match unit.split_once('/') {
        Some((n, d)) => (n, Some(d)),
        None => (unit, None),
    };
    add_unit_factors(&mut dims, num, 1);
    if let Some(d) = den {
        add_unit_factors(&mut dims, d, -1);
    }
    dims.retain(|_, v| *v != 0);
    dims
}

fn add_unit_factors(dims: &mut BTreeMap<String, i32>, part: &str, sign: i32) {
    for tok in part.split('*').map(str::trim) {
        if tok.is_empty() || tok == "1" {
            continue;
        }
        let (base, pow) = match tok.split_once('^') {
            Some((b, p)) => (b.trim(), p.trim().parse::<i32>().unwrap_or(1)),
            None => (tok, 1),
        };
        *dims.entry(base.to_owned()).or_insert(0) += sign * pow;
    }
}

fn combine_dims(
    a: &BTreeMap<String, i32>,
    b: &BTreeMap<String, i32>,
    sign: i32,
) -> BTreeMap<String, i32> {
    let mut out = a.clone();
    for (k, v) in b {
        *out.entry(k.clone()).or_insert(0) += sign * v;
    }
    out.retain(|_, v| *v != 0);
    out
}

pub(super) fn apply_binary(
    op: BinOp,
    lv: &Value,
    rv: &Value,
    line: usize,
) -> Result<Value, Control> {
    if matches!(
        (op, lv, rv),
        (BinOp::Div, Value::Quantity(..), _) | (BinOp::Div, _, Value::Quantity(..))
    ) {
        return divide_quantities(lv, rv, line);
    }
    if let Some(q) = apply_quantity_binary(op, lv, rv) {
        return Ok(q);
    }
    if matches!(lv, Value::Decimal(_)) || matches!(rv, Value::Decimal(_)) {
        return apply_decimal_binary(op, lv, rv, line);
    }
    if is_float_broadcast_pair(op, lv, rv) {
        return apply_float_broadcast(op, lv, rv, line);
    }
    match (op, lv, rv) {
        (BinOp::Eq, _, _) => Ok(Value::Bool(lv == rv)),
        (BinOp::Ne, _, _) => Ok(Value::Bool(lv != rv)),
        (_, Value::Int(a), Value::Int(b)) => integer_binary(op, *a, *b, line),
        (_, Value::Float(a), Value::Float(b)) => float_binary(op, *a, *b, line),
        #[allow(clippy::cast_precision_loss)]
        (BinOp::Pow, Value::Float(a), Value::Int(b)) => Ok(Value::Float(a.powf(*b as f64))),
        (BinOp::Add, Value::Text(a), Value::Text(b)) => Ok(Value::Text(format!("{a}{b}"))),
        (_, Value::Text(a), Value::Text(b)) => Ok(ordered_result(op, a, b)),
        (BinOp::Add, Value::List(a), Value::List(b)) => {
            let mut out = a.clone();
            out.extend(b.clone());
            Ok(Value::List(out))
        }
        _ => Err(Control::Fault(VmFault::new(
            prpl_diag::code::F003,
            line,
            prpl_diag::error_text!(unsupported_operands),
        ))),
    }
}

fn ordered_result<T: PartialOrd + Copy>(op: BinOp, a: T, b: T) -> Value {
    match op {
        BinOp::Lt => Value::Bool(a < b),
        BinOp::Le => Value::Bool(a <= b),
        BinOp::Gt => Value::Bool(a > b),
        BinOp::Ge => Value::Bool(a >= b),
        _ => Value::Null,
    }
}

fn integer_binary(op: BinOp, a: i64, b: i64, line: usize) -> Result<Value, Control> {
    let checked_int = |value: Option<i64>| {
        value.map(Value::Int).ok_or_else(|| {
            Control::Fault(VmFault::new(
                prpl_diag::code::F002,
                line,
                prpl_diag::runtime::INTEGER_OVERFLOW,
            ))
        })
    };
    match op {
        BinOp::Add => checked_int(a.checked_add(b)),
        BinOp::Sub => checked_int(a.checked_sub(b)),
        BinOp::Mul => checked_int(a.checked_mul(b)),
        BinOp::Rem => {
            if b == 0 {
                return Err(Control::Fault(VmFault::new(
                    prpl_diag::code::F004,
                    line,
                    prpl_diag::native::DIVISION_BY_ZERO,
                )));
            }
            if a == i64::MIN && b == -1 {
                return Ok(Value::Int(0));
            }
            checked_int(a.checked_rem(b))
        }
        BinOp::Pow => {
            let exp = u64::try_from(b).map_err(|_| {
                Control::Fault(VmFault::new(
                    prpl_diag::code::F002,
                    line,
                    prpl_diag::runtime::NEGATIVE_EXPONENT,
                ))
            })?;
            checked_int(prpl_stdlib::builtins::checked_pow_i64(a, exp))
        }
        _ => Ok(ordered_result(op, a, b)),
    }
}

fn float_binary(op: BinOp, a: f64, b: f64, line: usize) -> Result<Value, Control> {
    match op {
        BinOp::Add => Ok(Value::Float(a + b)),
        BinOp::Sub => Ok(Value::Float(a - b)),
        BinOp::Mul => Ok(Value::Float(a * b)),
        BinOp::Div => {
            if b == 0.0 {
                return Err(Control::Fault(VmFault::new(
                    prpl_diag::code::F004,
                    line,
                    prpl_diag::native::DIVISION_BY_ZERO,
                )));
            }
            Ok(Value::Float(a / b))
        }
        BinOp::Rem => {
            if b == 0.0 {
                return Err(Control::Fault(VmFault::new(
                    prpl_diag::code::F004,
                    line,
                    prpl_diag::native::DIVISION_BY_ZERO,
                )));
            }
            Ok(Value::Float(a % b))
        }
        BinOp::Pow => Ok(Value::Float(a.powf(b))),
        _ => Ok(ordered_result(op, a, b)),
    }
}

fn is_float_array(v: &Value) -> bool {
    match v {
        Value::FloatList(_) => true,
        Value::List(xs) => xs
            .first()
            .is_some_and(|e| matches!(e, Value::Float(_)) || is_float_array(e)),
        _ => false,
    }
}

fn is_float_or_array(v: &Value) -> bool {
    matches!(v, Value::Float(_))
        || matches!(v, Value::List(items) if items.is_empty())
        || is_float_array(v)
}

fn array_ndim(v: &Value) -> usize {
    match v {
        Value::FloatList(_) => 1,
        Value::List(xs) => 1 + xs.first().map_or(0, array_ndim),
        _ => 0,
    }
}

fn apply_float_broadcast(op: BinOp, lv: &Value, rv: &Value, line: usize) -> Result<Value, Control> {
    if matches!(lv, Value::FloatList(_)) || matches!(rv, Value::FloatList(_)) {
        return apply_float_broadcast(
            op,
            &lv.clone().materialize(),
            &rv.clone().materialize(),
            line,
        );
    }
    broadcast_elements(op, lv, rv, line)
}

fn broadcast_elements(op: BinOp, lv: &Value, rv: &Value, line: usize) -> Result<Value, Control> {
    match (lv, rv) {
        (Value::Float(a), Value::Float(b)) => float_binary(op, *a, *b, line),
        (Value::List(xs), Value::Float(_)) => {
            let mut out = Vec::with_capacity(xs.len());
            for x in xs {
                out.push(apply_float_broadcast(op, x, rv, line)?);
            }
            Ok(Value::List(out))
        }
        (Value::Float(_), Value::List(ys)) => {
            let mut out = Vec::with_capacity(ys.len());
            for y in ys {
                out.push(apply_float_broadcast(op, lv, y, line)?);
            }
            Ok(Value::List(out))
        }
        (Value::List(xs), Value::List(ys)) => {
            let dl = array_ndim(lv);
            let dr = array_ndim(rv);
            if dl > dr {
                let mut out = Vec::with_capacity(xs.len());
                for x in xs {
                    out.push(apply_float_broadcast(op, x, rv, line)?);
                }
                return Ok(Value::List(out));
            }
            if dr > dl {
                let mut out = Vec::with_capacity(ys.len());
                for y in ys {
                    out.push(apply_float_broadcast(op, lv, y, line)?);
                }
                return Ok(Value::List(out));
            }
            broadcast_peers(op, xs, ys, line)
        }
        _ => Ok(Value::Null),
    }
}

fn broadcast_peers(op: BinOp, xs: &[Value], ys: &[Value], line: usize) -> Result<Value, Control> {
    let n = if xs.len() == ys.len() {
        xs.len()
    } else if xs.len() == 1 {
        ys.len()
    } else if ys.len() == 1 {
        xs.len()
    } else {
        return Err(Control::Fault(VmFault::new(
            prpl_diag::code::F009,
            line,
            prpl_diag::runtime::array_shape(xs.len(), ys.len()),
        )));
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let a = if xs.len() == 1 { &xs[0] } else { &xs[i] };
        let b = if ys.len() == 1 { &ys[0] } else { &ys[i] };
        out.push(apply_float_broadcast(op, a, b, line)?);
    }
    Ok(Value::List(out))
}

fn divide_quantities(lv: &Value, rv: &Value, line: usize) -> Result<Value, Control> {
    let empty = BTreeMap::new();
    let parts = |value: &Value| match value {
        Value::Quantity(n, dims) => Some((*n, dims.clone())),
        Value::Float(n) => Some((*n, empty.clone())),
        _ => None,
    };
    let (Some((a, da)), Some((b, db))) = (parts(lv), parts(rv)) else {
        return Err(Control::Fault(VmFault::new(
            prpl_diag::code::F003,
            line,
            prpl_diag::error_text!(unsupported_operands),
        )));
    };
    if b == 0.0 {
        return Err(Control::Fault(VmFault::new(
            prpl_diag::code::F004,
            line,
            prpl_diag::native::DIVISION_BY_ZERO,
        )));
    }
    let dims = combine_dims(&da, &db, -1);
    if dims.is_empty() {
        Ok(Value::Float(a / b))
    } else {
        Ok(Value::Quantity(a / b, dims))
    }
}

fn apply_quantity_binary(op: BinOp, lv: &Value, rv: &Value) -> Option<Value> {
    match (op, lv, rv) {
        (BinOp::Add, Value::Quantity(a, da), Value::Quantity(b, _)) => {
            Some(Value::Quantity(a + b, da.clone()))
        }
        (BinOp::Sub, Value::Quantity(a, da), Value::Quantity(b, _)) => {
            Some(Value::Quantity(a - b, da.clone()))
        }
        (BinOp::Mul, Value::Quantity(a, da), Value::Quantity(b, db)) => {
            Some(Value::Quantity(a * b, combine_dims(da, db, 1)))
        }
        (BinOp::Mul, Value::Quantity(a, da), Value::Float(b))
        | (BinOp::Mul, Value::Float(b), Value::Quantity(a, da)) => {
            Some(Value::Quantity(a * b, da.clone()))
        }
        #[allow(clippy::cast_precision_loss)]
        (BinOp::Pow, Value::Quantity(a, da), Value::Int(exp)) => {
            let scale = i32::try_from(*exp).unwrap_or(1);
            let mut dims = BTreeMap::new();
            for (k, v) in da {
                let nv = v * scale;
                if nv != 0 {
                    dims.insert(k.clone(), nv);
                }
            }
            Some(Value::Quantity(a.powf(*exp as f64), dims))
        }
        _ => None,
    }
}

pub(crate) fn validation_err(field: &str, msg: &str) -> Value {
    let mut fields = BTreeMap::new();
    fields.insert("field".to_owned(), Value::Text(field.to_owned()));
    fields.insert("path".to_owned(), Value::Text(field.to_owned()));
    Value::Err {
        kind: "ValidationError".to_owned(),
        message: msg.to_owned(),
        fields,
    }
}

pub(crate) fn json_to_value(v: serde_json::Value) -> Value {
    match v {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else if let Some(i) = n.as_u64() {
                Value::Unsigned(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Value::Text(s),
        serde_json::Value::Array(arr) => Value::List(arr.into_iter().map(json_to_value).collect()),
        serde_json::Value::Object(obj) => Value::Record(
            obj.into_iter()
                .map(|(k, val)| (k, json_to_value(val)))
                .collect::<IndexMap<_, _>>(),
        ),
    }
}

pub(crate) fn as_i64(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Int(n)) => *n,
        _ => 0,
    }
}

#[allow(clippy::cast_sign_loss)]
pub(crate) fn as_u64(v: Option<&Value>) -> u64 {
    as_i64(v) as u64
}

pub(crate) fn as_f64(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Float(f) | Value::Quantity(f, _)) => *f,
        #[allow(clippy::cast_precision_loss)]
        Some(Value::Int(i)) => *i as f64,
        Some(Value::Decimal(s)) => prpl_stdlib::decimal::to_float(s).unwrap_or(0.0),
        _ => 0.0,
    }
}

fn value_to_decimal_str(v: &Value) -> Option<String> {
    match v {
        Value::Decimal(s) => Some(s.clone()),
        Value::Int(i) => Some(prpl_stdlib::decimal::from_int(*i)),
        Value::Float(f) if f.is_finite() => Some(format!("{f}")),
        _ => None,
    }
}

fn is_float_broadcast_pair(op: BinOp, lv: &Value, rv: &Value) -> bool {
    matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div)
        && (is_float_array(lv) || is_float_array(rv))
        && is_float_or_array(lv)
        && is_float_or_array(rv)
}

fn decimal_fault(msg: &str, line: usize) -> Control {
    let code = if msg == prpl_diag::native::DECIMAL_DIV_ZERO {
        prpl_diag::code::F004
    } else {
        prpl_diag::code::F002
    };
    Control::Fault(VmFault::new(code, line, msg))
}

fn apply_decimal_pow(a: &str, rv: &Value, line: usize) -> Result<Value, Control> {
    let exp = match rv {
        Value::Int(i) => *i,
        Value::Decimal(s) => s
            .trim()
            .parse::<i64>()
            .map_err(|_| decimal_fault(prpl_diag::native::INVALID_DECIMAL, line))?,
        #[allow(clippy::cast_possible_truncation)]
        Value::Float(f) if f.fract() == 0.0 => *f as i64,
        _ => return Err(decimal_fault(prpl_diag::native::INVALID_DECIMAL, line)),
    };
    prpl_stdlib::decimal::pow(a, exp)
        .map(Value::Decimal)
        .map_err(|m| decimal_fault(m, line))
}

fn apply_decimal_cmp(op: BinOp, a: &str, b: &str, line: usize) -> Result<Value, Control> {
    let ord = prpl_stdlib::decimal::cmp(a, b).map_err(|m| decimal_fault(m, line))?;
    Ok(Value::Bool(match op {
        BinOp::Eq => ord == 0,
        BinOp::Ne => ord != 0,
        BinOp::Lt => ord < 0,
        BinOp::Le => ord <= 0,
        BinOp::Gt => ord > 0,
        BinOp::Ge => ord >= 0,
        _ => false,
    }))
}

fn apply_decimal_binary(op: BinOp, lv: &Value, rv: &Value, line: usize) -> Result<Value, Control> {
    let (Some(a), Some(b)) = (value_to_decimal_str(lv), value_to_decimal_str(rv)) else {
        return Ok(match op {
            BinOp::Eq => Value::Bool(false),
            BinOp::Ne => Value::Bool(true),
            _ => Value::Null,
        });
    };
    match op {
        BinOp::Add => prpl_stdlib::decimal::add(&a, &b)
            .map(Value::Decimal)
            .map_err(|m| decimal_fault(m, line)),
        BinOp::Sub => prpl_stdlib::decimal::sub(&a, &b)
            .map(Value::Decimal)
            .map_err(|m| decimal_fault(m, line)),
        BinOp::Mul => prpl_stdlib::decimal::mul(&a, &b)
            .map(Value::Decimal)
            .map_err(|m| decimal_fault(m, line)),
        BinOp::Div => prpl_stdlib::decimal::div_auto(&a, &b)
            .map(Value::Decimal)
            .map_err(|m| decimal_fault(m, line)),
        BinOp::Pow => apply_decimal_pow(&a, rv, line),
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            apply_decimal_cmp(op, &a, &b, line)
        }
        _ => Ok(Value::Null),
    }
}

pub(crate) fn extract_floats(v: Option<&Value>) -> Vec<f64> {
    match v {
        Some(Value::List(xs)) => xs
            .iter()
            .filter_map(|x| match x {
                Value::Float(f) => Some(*f),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}
