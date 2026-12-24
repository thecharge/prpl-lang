//! Collection, stream, numeric, matrix, and checksum built-ins for `prpl-vm`.

use crate::eval::{Control, Vm, as_f64, as_i64, as_u64};
use crate::value::{StreamOp, Value, VmFault, show_value};
use prpl_stdlib::{checked_div_i64, checked_float_to_i64, floor_f64, round_f64};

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
            "min" | "max" => Ok(Some(match args {
                [Value::List(items)] => crate::methods::list_extremum(items, name == "min"),
                _ => Value::Null,
            })),
            "range" => match args {
                [Value::Int(start), Value::Int(end)] => {
                    self.range_values(*start, *end, false, line).map(Some)
                }
                _ => Ok(Some(Value::Null)),
            },
            "first" => Ok(Some(first_value(args.first()))),
            "take" => Ok(Some(take_values(args))),
            "collect" => self.collect_values(args),
            "sort" => Ok(Some(match args {
                [Value::List(items)] => crate::methods::list_sort(items),
                _ => Value::List(Vec::new()),
            })),
            "map" => self.eval_map_builtin(args, line).map(Some),
            "filter" => self.eval_filter_builtin(args, line).map(Some),
            _ => Ok(None),
        }
    }

    fn collect_values(&mut self, args: &[Value]) -> Result<Option<Value>, Control> {
        match args.first().cloned() {
            Some(Value::Stream(op)) => Ok(Some(Value::List(self.materialize_stream(*op)?))),
            Some(Value::Text(s) | Value::JsonText(s)) => Ok(Some(Value::List(
                s.chars().map(|c| Value::Text(c.to_string())).collect(),
            ))),
            Some(other) => Ok(Some(other)),
            None => Ok(Some(Value::List(Vec::new()))),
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
            Some(Value::Text(s) | Value::JsonText(s)) => {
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
            Some(Value::Text(s) | Value::JsonText(s)) => {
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

fn first_value(value: Option<&Value>) -> Value {
    match value {
        Some(Value::List(items)) => items.first().cloned().unwrap_or(Value::Null),
        Some(Value::Text(text) | Value::JsonText(text)) => text
            .chars()
            .next()
            .map_or(Value::Null, |c| Value::Text(c.to_string())),
        _ => Value::Null,
    }
}

fn take_values(args: &[Value]) -> Value {
    let n = usize::try_from(as_i64(args.get(1))).unwrap_or(0);
    match args.first().cloned() {
        Some(Value::Stream(inner)) => Value::Stream(Box::new(StreamOp::Take { inner, limit: n })),
        Some(Value::List(xs)) => Value::List(xs.into_iter().take(n).collect()),
        Some(Value::Text(s) | Value::JsonText(s)) => Value::List(
            s.chars()
                .take(n)
                .map(|c| Value::Text(c.to_string()))
                .collect(),
        ),
        _ => Value::List(Vec::new()),
    }
}

fn integer_quotient(args: &[Value], line: usize) -> Result<Value, Control> {
    match args {
        [Value::Int(a), Value::Int(b)] => checked_div_i64(*a, *b).map(Value::Int).map_err(|code| {
            Control::Fault(VmFault::new(
                code,
                line,
                prpl_diag::runtime::division_fault(code),
            ))
        }),
        [a, b] if crate::eval::words::wide_pair(a, b) => {
            crate::eval::words::binary(prpl_syntax::ast::BinOp::Div, None, a, b, line)
        }
        _ => Err(Control::Fault(VmFault::new(
            prpl_diag::code::F002,
            line,
            prpl_diag::native::EXPECTED_INT,
        ))),
    }
}

pub(super) fn eval_math_builtin(
    name: &str,
    args: &[Value],
    line: usize,
) -> Result<Option<Value>, Control> {
    match name {
        "div" => integer_quotient(args, line).map(Some),
        "abs" => absolute(args, line),
        "dot_i8" | "norm2_i8" => signed_product(name, args, line).map(Some),
        "sqrt" => Ok(Some(Value::Float(as_f64(args.first()).sqrt()))),
        "round" => {
            let r = round_f64(as_f64(args.first())).map_err(|code| {
                Control::Fault(VmFault::new(code, line, prpl_diag::runtime::INVALID_FLOAT))
            })?;
            Ok(Some(Value::Int(r)))
        }
        "floor" => {
            let r = floor_f64(as_f64(args.first())).map_err(|code| {
                Control::Fault(VmFault::new(code, line, prpl_diag::runtime::INVALID_FLOAT))
            })?;
            Ok(Some(Value::Int(r)))
        }
        "int" => eval_int_cast(args.first(), line).map(Some),
        "float" => Ok(Some(Value::Float(as_f64(args.first())))),
        "decimal" => eval_decimal_cast(args.first(), line).map(Some),
        "sum" | "mean" => reduce_numbers(args.first(), name == "mean", line).map(Some),
        _ => Ok(None),
    }
}

fn absolute(args: &[Value], line: usize) -> Result<Option<Value>, Control> {
    match args.first() {
        Some(Value::Int(v)) => v.checked_abs().map(|x| Some(Value::Int(x))).ok_or_else(|| {
            Control::Fault(VmFault::new(
                prpl_diag::code::F002,
                line,
                prpl_diag::runtime::INTEGER_OVERFLOW,
            ))
        }),
        Some(Value::Float(f)) => Ok(Some(Value::Float(f.abs()))),
        _ => Ok(Some(Value::Int(0))),
    }
}

fn eval_decimal_cast(arg: Option<&Value>, line: usize) -> Result<Value, Control> {
    let raw = match arg {
        Some(Value::Decimal(s)) => return Ok(Value::Decimal(s.clone())),
        Some(Value::Int(i)) => return Ok(Value::Decimal(prpl_stdlib::decimal::from_int(*i))),
        Some(Value::Float(f)) => format!("{f}"),
        Some(Value::Text(s) | Value::JsonText(s)) => s.trim().to_owned(),
        _ => {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F002,
                line,
                prpl_diag::native::INVALID_DECIMAL,
            )));
        }
    };
    prpl_stdlib::decimal::cmp(&raw, "0")
        .map_err(|msg| Control::Fault(VmFault::new(prpl_diag::code::F002, line, msg)))?;
    Ok(Value::Decimal(raw))
}

fn eval_int_cast(arg: Option<&Value>, line: usize) -> Result<Value, Control> {
    match arg {
        Some(Value::Float(f)) => checked_float_to_i64(*f).map(Value::Int).map_err(|code| {
            Control::Fault(VmFault::new(code, line, prpl_diag::runtime::INVALID_FLOAT))
        }),
        Some(Value::Int(i)) => Ok(Value::Int(*i)),
        Some(Value::Bool(b)) => Ok(Value::Int(i64::from(*b))),
        Some(Value::Text(s) | Value::JsonText(s)) => {
            Ok(Value::Int(s.trim().parse::<i64>().unwrap_or(0)))
        }
        _ => Ok(Value::Int(0)),
    }
}

fn reduction_error(line: usize) -> Control {
    Control::Fault(VmFault::new(
        prpl_diag::code::F003,
        line,
        prpl_diag::native::REDUCTION_INPUTS,
    ))
}

fn integer_sum(xs: &[Value], line: usize) -> Result<Value, Control> {
    let mut total = 0_i64;
    for v in xs {
        let Value::Int(n) = v else {
            return Err(reduction_error(line));
        };
        total = total.checked_add(*n).ok_or_else(|| {
            Control::Fault(VmFault::new(
                prpl_diag::code::F002,
                line,
                prpl_diag::native::WHOLE_NUMBER_OVERFLOW,
            ))
        })?;
    }
    Ok(Value::Int(total))
}

fn average_or_sum(
    n: usize,
    mean: bool,
    line: usize,
    at: impl FnMut(usize) -> f64,
) -> Result<f64, Control> {
    if mean && n == 0 {
        return Err(Control::Fault(VmFault::new(
            prpl_diag::code::F004,
            line,
            prpl_diag::native::MEAN_OF_EMPTY_LIST,
        )));
    }
    let sum = prpl_stdlib::builtins::tree_sum_indexed(n, at);
    #[allow(clippy::cast_precision_loss)]
    Ok(if mean { sum / n as f64 } else { sum })
}

fn reduce_numbers(arg: Option<&Value>, mean: bool, line: usize) -> Result<Value, Control> {
    let xs: &[Value] = match arg {
        Some(Value::List(values)) => values,
        Some(Value::InputList(values)) => values,
        Some(Value::FloatList(values)) => {
            return average_or_sum(values.len(), mean, line, |i| values[i]).map(Value::Float);
        }
        _ => return Err(reduction_error(line)),
    };
    if !mean && matches!(xs.first(), None | Some(Value::Int(_))) {
        return integer_sum(xs, line);
    }
    let unit = match xs.first() {
        Some(Value::Quantity(_, dims)) => Some(dims),
        _ => None,
    };
    for x in xs {
        match x {
            Value::Quantity(_, dims) if Some(dims) == unit => {}
            Value::Float(_) | Value::Int(_) if unit.is_none() => {}
            _ => return Err(reduction_error(line)),
        }
    }
    let result = average_or_sum(xs.len(), mean, line, |i| as_f64(Some(&xs[i])))?;
    Ok(unit.map_or(Value::Float(result), |dims| {
        Value::Quantity(result, dims.clone())
    }))
}

pub(super) fn eval_matmul(args: &[Value], line: usize) -> Result<Value, Control> {
    let (Some(Value::List(a_rows)), Some(Value::List(b_rows))) = (args.first(), args.get(1)) else {
        return Err(Control::Fault(VmFault::new(
            prpl_diag::code::F009,
            line,
            prpl_diag::runtime::MATRIX_RANK,
        )));
    };
    let mat_a = extract_matrix(a_rows, line, prpl_diag::native::MATMUL_JAGGED_LEFT_MATRIX)?;
    let mat_b = extract_matrix(b_rows, line, prpl_diag::native::MATMUL_JAGGED_RIGHT_MATRIX)?;
    let rows_a = mat_a.len();
    let cols_a = mat_a.first().map_or(0, Vec::len);
    let rows_b = mat_b.len();
    let cols_b = mat_b.first().map_or(0, Vec::len);
    if cols_a != rows_b {
        return Err(Control::Fault(VmFault::new(
            prpl_diag::code::F009,
            line,
            prpl_diag::runtime::matrix_shape(rows_a, cols_a, rows_b, cols_b),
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

fn extract_matrix(rows: &[Value], line: usize, jagged: &str) -> Result<Vec<Vec<f64>>, Control> {
    let mut mat = Vec::with_capacity(rows.len());
    for r in rows {
        let Value::List(cols) = r else {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F009,
                line,
                prpl_diag::runtime::EXPECTED_MATRIX,
            )));
        };
        if mat
            .first()
            .is_some_and(|first: &Vec<f64>| first.len() != cols.len())
        {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F009,
                line,
                jagged,
            )));
        }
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

fn signed_product(name: &str, args: &[Value], line: usize) -> Result<Value, Control> {
    let invalid = || {
        Control::Fault(VmFault::new(
            prpl_diag::code::F005,
            line,
            prpl_diag::native::INVALID_BYTE_VECTORS,
        ))
    };
    let (a, b) = match (name, args) {
        ("dot_i8", [Value::List(a), Value::List(b)]) => (a, b),
        ("norm2_i8", [Value::List(a)]) => (a, a),
        _ => return Err(invalid()),
    };
    if a.len() != b.len() || a.len() as u64 > (i64::MAX / 16384) as u64 {
        return Err(invalid());
    }
    let mut total = 0_i64;
    for (x, y) in a.iter().zip(b) {
        let (Value::Int(x), Value::Int(y)) = (x, y) else {
            return Err(invalid());
        };
        let left = i8::try_from(*x).map_err(|_| invalid())?;
        let right = i8::try_from(*y).map_err(|_| invalid())?;
        total += i64::from(left) * i64::from(right);
    }
    Ok(Value::Int(total))
}

#[test]
fn decimal_builtin_converts_values_and_reports_the_call_site() {
    for (input, expected) in [
        (Value::Decimal("3.00".into()), "3.00"),
        (Value::Int(-7), "-7"),
        (Value::Float(1.125), "1.125"),
        (Value::Text(" 0.0070 ".into()), "0.0070"),
    ] {
        let result = eval_math_builtin("decimal", &[input], 17).unwrap();
        assert!(matches!(result, Some(Value::Decimal(s)) if s == expected));
    }
    for bad in [
        Value::Null,
        Value::Text("1..0".into()),
        Value::Float(f64::NEG_INFINITY),
        Value::Float(f64::NAN),
    ] {
        assert!(matches!(eval_math_builtin("decimal", &[bad], 17),
            Err(Control::Fault(f)) if f.line == 17 && f.code == "F002" && f.message == prpl_diag::native::INVALID_DECIMAL));
    }
}
