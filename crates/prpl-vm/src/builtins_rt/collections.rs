//! Collection, stream, numeric, matrix, and checksum built-ins for `prpl-vm`.

use crate::eval::{Control, Vm, as_f64, as_i64, as_u64, extract_floats};
use crate::value::{StreamOp, Value, VmFault, show_value};
use prpl_stdlib::{
    checked_div_i64, checked_float_to_i64, floor_f64, round_f64, sort_f64, tree_sum_f64,
};

impl Vm<'_> {
    pub(super) fn eval_collection_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match name {
            "upper" => Ok(Some(Value::Text(
                show_value(args.first().unwrap_or(&Value::Void)).to_uppercase(),
            ))),
            "lower" => Ok(Some(Value::Text(
                show_value(args.first().unwrap_or(&Value::Void)).to_lowercase(),
            ))),
            "first" => match args.first() {
                Some(Value::List(xs)) => Ok(Some(xs.first().cloned().unwrap_or(Value::Null))),
                Some(Value::Text(s)) => Ok(Some(
                    s.chars()
                        .next()
                        .map_or(Value::Null, |c| Value::Text(c.to_string())),
                )),
                _ => Ok(Some(Value::Null)),
            },
            "take" => {
                let n = usize::try_from(as_i64(args.get(1))).unwrap_or(0);
                match args.first().cloned() {
                    Some(Value::Stream(inner)) => {
                        Ok(Some(Value::Stream(Box::new(StreamOp::Take {
                            inner,
                            limit: n,
                        }))))
                    }
                    Some(Value::List(xs)) => {
                        Ok(Some(Value::List(xs.into_iter().take(n).collect())))
                    }
                    Some(Value::Text(s)) => Ok(Some(Value::List(
                        s.chars()
                            .take(n)
                            .map(|c| Value::Text(c.to_string()))
                            .collect(),
                    ))),
                    _ => Ok(Some(Value::List(Vec::new()))),
                }
            }
            "collect" => match args.first().cloned() {
                Some(Value::Stream(op)) => Ok(Some(Value::List(self.materialize_stream(*op)?))),
                Some(Value::Text(s)) => Ok(Some(Value::List(
                    s.chars().map(|c| Value::Text(c.to_string())).collect(),
                ))),
                Some(other) => Ok(Some(other)),
                None => Ok(Some(Value::List(Vec::new()))),
            },
            "sort" => {
                let Value::List(mut xs) = args.first().cloned().unwrap_or(Value::List(Vec::new()))
                else {
                    return Ok(Some(Value::List(Vec::new())));
                };
                if xs.first().is_some_and(|v| matches!(v, Value::Float(_))) {
                    let fs = extract_floats(args.first());
                    return Ok(Some(Value::List(
                        sort_f64(&fs).into_iter().map(Value::Float).collect(),
                    )));
                }
                xs.sort_by_key(show_value);
                Ok(Some(Value::List(xs)))
            }
            "map" => self.eval_map_builtin(args, line).map(Some),
            "filter" => self.eval_filter_builtin(args, line).map(Some),
            _ => Ok(None),
        }
    }

    fn eval_map_builtin(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        let func = args.get(1).cloned().unwrap_or(Value::Null);
        match args.first().cloned() {
            Some(Value::Stream(inner)) => {
                Ok(Value::Stream(Box::new(StreamOp::Map { inner, func, line })))
            }
            Some(Value::List(xs)) => {
                let mut out = Vec::with_capacity(xs.len());
                for x in xs {
                    out.push(self.invoke_value(func.clone(), vec![x], line)?);
                }
                Ok(Value::List(out))
            }
            Some(Value::Text(s)) => {
                let mut out = Vec::new();
                for ch in s.chars() {
                    out.push(self.invoke_value(
                        func.clone(),
                        vec![Value::Text(ch.to_string())],
                        line,
                    )?);
                }
                Ok(Value::List(out))
            }
            _ => Ok(Value::List(Vec::new())),
        }
    }

    fn eval_filter_builtin(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        let func = args.get(1).cloned().unwrap_or(Value::Null);
        match args.first().cloned() {
            Some(Value::Stream(inner)) => Ok(Value::Stream(Box::new(StreamOp::Filter {
                inner,
                pred: func,
                line,
            }))),
            Some(Value::List(xs)) => {
                let mut out = Vec::new();
                for x in xs {
                    if self.invoke_value(func.clone(), vec![x.clone()], line)? == Value::Bool(true)
                    {
                        out.push(x);
                    }
                }
                Ok(Value::List(out))
            }
            Some(Value::Text(s)) => {
                let mut out = Vec::new();
                for ch in s.chars() {
                    let v = Value::Text(ch.to_string());
                    if self.invoke_value(func.clone(), vec![v.clone()], line)? == Value::Bool(true)
                    {
                        out.push(v);
                    }
                }
                Ok(Value::List(out))
            }
            _ => Ok(Value::List(Vec::new())),
        }
    }
}

pub(super) fn eval_math_builtin(
    name: &str,
    args: &[Value],
    line: usize,
) -> Result<Option<Value>, Control> {
    match name {
        "div" => {
            let q = checked_div_i64(as_i64(args.first()), as_i64(args.get(1)))
                .map_err(|code| Control::Fault(VmFault::new(code, line, "division error")))?;
            Ok(Some(Value::Int(q)))
        }
        "abs" => match args.first() {
            Some(Value::Int(v)) => v
                .checked_abs()
                .map(|x| Some(Value::Int(x)))
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
            Some(Value::Float(f)) => Ok(Some(Value::Float(f.abs()))),
            _ => Ok(Some(Value::Int(0))),
        },
        "sqrt" => Ok(Some(Value::Float(as_f64(args.first()).sqrt()))),
        "round" => {
            let r = round_f64(as_f64(args.first()))
                .map_err(|code| Control::Fault(VmFault::new(code, line, "invalid float")))?;
            Ok(Some(Value::Int(r)))
        }
        "floor" => {
            let r = floor_f64(as_f64(args.first()))
                .map_err(|code| Control::Fault(VmFault::new(code, line, "invalid float")))?;
            Ok(Some(Value::Int(r)))
        }
        "int" => eval_int_cast(args.first(), line).map(Some),
        "float" => match args.first() {
            #[allow(clippy::cast_precision_loss)]
            Some(Value::Int(i)) => Ok(Some(Value::Float(*i as f64))),
            Some(Value::Float(f)) => Ok(Some(Value::Float(*f))),
            _ => Ok(Some(Value::Float(0.0))),
        },
        "sum" => eval_sum(args.first(), line).map(Some),
        "mean" => {
            let fs = extract_floats(args.first());
            if fs.is_empty() {
                return Err(Control::Fault(VmFault::new(
                    "F004",
                    line,
                    "mean of empty list",
                )));
            }
            #[allow(clippy::cast_precision_loss)]
            Ok(Some(Value::Float(tree_sum_f64(&fs) / (fs.len() as f64))))
        }
        _ => Ok(None),
    }
}

fn eval_int_cast(arg: Option<&Value>, line: usize) -> Result<Value, Control> {
    match arg {
        Some(Value::Float(f)) => checked_float_to_i64(*f)
            .map(Value::Int)
            .map_err(|code| Control::Fault(VmFault::new(code, line, "invalid float"))),
        Some(Value::Int(i)) => Ok(Value::Int(*i)),
        Some(Value::Bool(b)) => Ok(Value::Int(i64::from(*b))),
        Some(Value::Text(s)) => Ok(Value::Int(s.trim().parse::<i64>().unwrap_or(0))),
        _ => Ok(Value::Int(0)),
    }
}

fn eval_sum(arg: Option<&Value>, line: usize) -> Result<Value, Control> {
    let Value::List(xs) = arg.cloned().unwrap_or(Value::List(Vec::new())) else {
        return Ok(Value::Int(0));
    };
    if xs.first().is_some_and(|v| matches!(v, Value::Float(_))) {
        let fs = extract_floats(Some(&Value::List(xs)));
        return Ok(Value::Float(tree_sum_f64(&fs)));
    }
    let mut total = 0i64;
    for v in xs {
        if let Value::Int(n) = v {
            total = total
                .checked_add(n)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow")))?;
        }
    }
    Ok(Value::Int(total))
}

pub(super) fn eval_matmul(args: &[Value], line: usize) -> Result<Value, Control> {
    let (Some(Value::List(a_rows)), Some(Value::List(b_rows))) = (args.first(), args.get(1)) else {
        return Err(Control::Fault(VmFault::new(
            "F009",
            line,
            "matmul expects two 2D arrays",
        )));
    };
    let mat_a = extract_matrix(a_rows, line)?;
    let mat_b = extract_matrix(b_rows, line)?;
    let rows_a = mat_a.len();
    let cols_a = mat_a.first().map_or(0, Vec::len);
    let rows_b = mat_b.len();
    let cols_b = mat_b.first().map_or(0, Vec::len);
    if cols_a != rows_b {
        return Err(Control::Fault(VmFault::new(
            "F009",
            line,
            format!("matmul shape mismatch: ({rows_a}, {cols_a}) vs ({rows_b}, {cols_b})"),
        )));
    }
    let mut out = Vec::with_capacity(rows_a);
    for row_a in &mat_a {
        let mut row_out = Vec::with_capacity(cols_b);
        for col in 0..cols_b {
            let sum: f64 = row_a
                .iter()
                .zip(&mat_b)
                .map(|(&va, row_b)| va * row_b[col])
                .sum();
            row_out.push(Value::Float(sum));
        }
        out.push(Value::List(row_out));
    }
    Ok(Value::List(out))
}

fn extract_matrix(rows: &[Value], line: usize) -> Result<Vec<Vec<f64>>, Control> {
    let mut mat = Vec::with_capacity(rows.len());
    for r in rows {
        let Value::List(cols) = r else {
            return Err(Control::Fault(VmFault::new(
                "F009",
                line,
                "expected 2D matrix",
            )));
        };
        let mut row = Vec::with_capacity(cols.len());
        for c in cols {
            row.push(as_f64(Some(c)));
        }
        mat.push(row);
    }
    Ok(mat)
}

pub(super) fn eval_crc32(args: &[Value]) -> Value {
    let mut crc = u32::try_from(as_u64(args.first())).unwrap_or(0) ^ 0xFFFF_FFFF;
    let limit = usize::try_from(as_u64(args.get(2))).unwrap_or(usize::MAX);
    if let Some(Value::List(bytes)) = args.get(1) {
        for v in bytes.iter().take(limit) {
            let b = u8::try_from(as_u64(Some(v)) & 0xFF).unwrap_or(0);
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if (crc & 1) != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
    }
    Value::Int(i64::from(crc ^ 0xFFFF_FFFF))
}
