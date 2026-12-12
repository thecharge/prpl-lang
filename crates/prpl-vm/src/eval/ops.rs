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
    if let Some(q) = apply_quantity_binary(op, lv, rv) {
        return Ok(q);
    }
    if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div)
        && (is_float_array(lv) || is_float_array(rv))
        && (is_float_or_array(lv) && is_float_or_array(rv))
    {
        return apply_float_broadcast(op, lv, rv, line);
    }
    match (op, lv, rv) {
        (BinOp::Eq, _, _) => Ok(Value::Bool(lv == rv)),
        (BinOp::Ne, _, _) => Ok(Value::Bool(lv != rv)),
        (BinOp::Add, Value::Int(a), Value::Int(b)) => a
            .checked_add(*b)
            .map(Value::Int)
            .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
        (BinOp::Sub, Value::Int(a), Value::Int(b)) => a
            .checked_sub(*b)
            .map(Value::Int)
            .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
        (BinOp::Mul, Value::Int(a), Value::Int(b)) => a
            .checked_mul(*b)
            .map(Value::Int)
            .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
        (BinOp::Rem, Value::Int(a), Value::Int(b)) => {
            if *b == 0 {
                return Err(Control::Fault(VmFault::new(
                    "F004",
                    line,
                    "division by zero",
                )));
            }
            a.checked_rem(*b)
                .map(Value::Int)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow")))
        }
        (BinOp::Pow, Value::Int(a), Value::Int(b)) => {
            let exp = u32::try_from(*b)
                .map_err(|_| Control::Fault(VmFault::new("F002", line, "negative exponent")))?;
            a.checked_pow(exp)
                .map(Value::Int)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow")))
        }
        (BinOp::Lt, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a < b)),
        (BinOp::Le, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a <= b)),
        (BinOp::Gt, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a > b)),
        (BinOp::Ge, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a >= b)),
        (BinOp::Add, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
        (BinOp::Sub, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a - b)),
        (BinOp::Mul, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a * b)),
        (BinOp::Div, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a / b)),
        (BinOp::Pow, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a.powf(*b))),
        #[allow(clippy::cast_precision_loss)]
        (BinOp::Pow, Value::Float(a), Value::Int(b)) => Ok(Value::Float(a.powf(*b as f64))),
        (BinOp::Lt, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a < b)),
        (BinOp::Le, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a <= b)),
        (BinOp::Gt, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a > b)),
        (BinOp::Ge, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a >= b)),
        (BinOp::Add, Value::Text(a), Value::Text(b)) => Ok(Value::Text(format!("{a}{b}"))),
        (BinOp::Lt, Value::Text(a), Value::Text(b)) => Ok(Value::Bool(a < b)),
        (BinOp::Le, Value::Text(a), Value::Text(b)) => Ok(Value::Bool(a <= b)),
        (BinOp::Gt, Value::Text(a), Value::Text(b)) => Ok(Value::Bool(a > b)),
        (BinOp::Ge, Value::Text(a), Value::Text(b)) => Ok(Value::Bool(a >= b)),
        (BinOp::Add, Value::List(a), Value::List(b)) => {
            let mut out = a.clone();
            out.extend(b.clone());
            Ok(Value::List(out))
        }
        _ => Ok(Value::Null),
    }
}

fn is_float_array(v: &Value) -> bool {
    match v {
        Value::List(xs) => xs
            .first()
            .is_some_and(|e| matches!(e, Value::Float(_)) || is_float_array(e)),
        _ => false,
    }
}

fn is_float_or_array(v: &Value) -> bool {
    matches!(v, Value::Float(_)) || is_float_array(v)
}

fn array_ndim(v: &Value) -> usize {
    match v {
        Value::List(xs) => 1 + xs.first().map_or(0, array_ndim),
        _ => 0,
    }
}

fn apply_float_broadcast(op: BinOp, lv: &Value, rv: &Value, line: usize) -> Result<Value, Control> {
    match (lv, rv) {
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(match op {
            BinOp::Add => a + b,
            BinOp::Sub => a - b,
            BinOp::Mul => a * b,
            BinOp::Div => a / b,
            _ => unreachable!(),
        })),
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
            let n = if xs.len() == ys.len() {
                xs.len()
            } else if xs.len() == 1 {
                ys.len()
            } else if ys.len() == 1 {
                xs.len()
            } else {
                return Err(Control::Fault(VmFault::new(
                    "F009",
                    line,
                    format!("array shape mismatch: {} vs {}", xs.len(), ys.len()),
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
        _ => Ok(Value::Null),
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
        (BinOp::Div, Value::Quantity(a, da), Value::Quantity(b, db)) => {
            Some(Value::Quantity(a / b, combine_dims(da, db, -1)))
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
        Some(Value::Float(f)) => *f,
        #[allow(clippy::cast_precision_loss)]
        Some(Value::Int(i)) => *i as f64,
        _ => 0.0,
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
