//! Stable groups, followed by checked reductions over consecutive member ranges.
use super::order::{flag, order};
use super::{
    Checked, Column, LABEL, SCHEMA, V, assemble, bitmap, checked_frame, get, list, make_column,
    names, number, record, text,
};
use prpl_diag::native::{ARRAY_RANGE, WHOLE_NUMBER_OVERFLOW};
use prpl_stdlib::array::exact_float;

pub(super) fn groupby(args: &[V]) -> Checked<V> {
    let frame = checked_frame(&args[0])?;
    let keys = frame.select(&args[1])?;
    if keys.is_empty() {
        return Err(SCHEMA);
    }
    let include = flag(&args[2])?;
    let mut rows: Vec<_> = (0..frame.labels.len())
        .filter(|&i| include || keys.iter().all(|c| c.valid(i)))
        .collect();
    rows.sort_unstable_by(|&a, &b| order(&keys, a, b, true).then(a.cmp(&b)));
    let mut groups: Vec<_> = rows
        .chunk_by(|&a, &b| order(&keys, a, b, true).is_eq())
        .collect();
    groups.sort_unstable_by_key(|run| run[0]);
    let first: Vec<_> = groups.iter().map(|run| run[0]).collect();
    let sizes = groups
        .iter()
        .map(|run| i64::try_from(run.len()).map(V::Int).map_err(|_| SCHEMA))
        .collect::<Checked<_>>()?;
    let positions: Vec<_> = groups.into_iter().flatten().copied().collect();
    Ok(record([
        ("keys", frame.gather_ordered(&keys, &first)?),
        ("sizes", V::List(sizes)),
        ("table", frame.gather_ordered(&frame.cols, &positions)?),
    ]))
}

fn sizes(v: &V, groups: usize, n: usize) -> Checked<Vec<usize>> {
    let mut remaining = n;
    let input = list(v)?;
    if input.len() != groups {
        return Err(SCHEMA);
    }
    let mut out = Vec::with_capacity(groups);
    for value in input {
        let size = usize::try_from(number(value)?).map_err(|_| SCHEMA)?;
        if size == 0 || size > remaining {
            return Err(SCHEMA);
        }
        out.push(size);
        remaining -= size;
    }
    if remaining != 0 {
        return Err(SCHEMA);
    }
    Ok(out)
}

pub(super) fn dtype(op: &str, col: Column<'_>) -> Checked<&'static str> {
    if op == "count" {
        return Ok("i64");
    }
    if !matches!(col.dtype, "i32" | "i64" | "f64") {
        return Err(SCHEMA);
    }
    match op {
        "sum" if col.dtype != "f64" => Ok("i64"),
        "sum" | "mean" => Ok("f64"),
        "min" | "max" => match col.dtype {
            "i32" => Ok("i32"),
            "i64" => Ok("i64"),
            _ => Ok("f64"),
        },
        _ => Err(SCHEMA),
    }
}
fn extreme(a: &V, b: &V, minimum: bool) -> bool {
    match (a, b) {
        (V::Int(x), V::Int(y)) => {
            if minimum {
                x < y
            } else {
                x > y
            }
        }
        (V::Float(x), V::Float(y)) => {
            if x.is_nan() || y.is_nan() {
                return x.is_nan();
            }
            if *x == 0.0 && *y == 0.0 {
                return x.is_sign_negative() == minimum;
            }
            if minimum { x < y } else { x > y }
        }
        _ => unreachable!(),
    }
}
pub(super) fn as_float(cell: &V) -> Checked<f64> {
    match cell {
        V::Float(x) => Ok(*x),
        V::Int(x) => exact_float(*x).map_err(|_| ARRAY_RANGE),
        _ => Err(SCHEMA),
    }
}
fn sum_int<'a>(mut cells: impl Iterator<Item = &'a V>) -> Checked<V> {
    cells
        .try_fold(0i64, |acc, value| {
            acc.checked_add(number(value)?).ok_or(WHOLE_NUMBER_OVERFLOW)
        })
        .map(V::Int)
}
pub(super) fn reduce(
    col: Column<'_>,
    range: std::ops::Range<usize>,
    op: &str,
    ty: &str,
) -> Checked<(V, bool)> {
    reduce_into(col, range, op, ty, &mut Vec::new())
}

pub(super) fn reduce_into(
    col: Column<'_>,
    range: std::ops::Range<usize>,
    op: &str,
    ty: &str,
    samples: &mut Vec<f64>,
) -> Checked<(V, bool)> {
    let cells = range.filter(|&i| col.valid(i)).map(|i| &col.data[i]);
    let zero = if ty == "f64" {
        V::Float(0.0)
    } else {
        V::Int(0)
    };
    match op {
        "count" => Ok((
            V::Int(i64::try_from(cells.count()).map_err(|_| SCHEMA)?),
            true,
        )),
        "sum" if ty == "i64" => Ok((sum_int(cells)?, true)),
        "sum" | "mean" => {
            samples.clear();
            for value in cells {
                samples.push(as_float(value)?);
            }
            if samples.is_empty() {
                return Ok((zero, op == "sum"));
            }
            let sum = prpl_stdlib::tree_sum_f64(samples);
            let n = i64::try_from(samples.len()).map_err(|_| SCHEMA)?;
            let value = if op == "mean" {
                sum / exact_float(n).map_err(|_| ARRAY_RANGE)?
            } else {
                sum
            };
            Ok((V::Float(value), true))
        }
        _ => {
            let best = cells.reduce(|a, b| if extreme(b, a, op == "min") { b } else { a });
            Ok((best.cloned().unwrap_or(zero), best.is_some()))
        }
    }
}

fn aggregate(col: Column<'_>, sizes: &[usize], op: &str) -> Checked<V> {
    let ty = dtype(op, col)?;
    let mut values = Vec::with_capacity(sizes.len());
    let mut flags = Vec::with_capacity(sizes.len());
    let mut samples = Vec::new();
    let mut start = 0;
    for &size in sizes {
        let (value, valid) = reduce_into(col, start..start + size, op, ty, &mut samples)?;
        values.push(value);
        flags.push(valid);
        start += size;
    }
    Ok(make_column(
        op,
        ty,
        V::List(values),
        bitmap(flags.into_iter()),
    ))
}
pub(super) fn agg(method: &str, args: &[V]) -> Checked<V> {
    let keys = checked_frame(get(&args[0], "keys")?)?;
    let table = checked_frame(get(&args[0], "table")?)?;
    let sizes = sizes(
        get(&args[0], "sizes")?,
        keys.labels.len(),
        table.labels.len(),
    )?;
    let col = table.column(text(&args[1])?)?;
    let ops = if method == "agg" {
        names(&args[2])?
    } else {
        vec![method]
    };
    if ops.is_empty() {
        return Err(SCHEMA);
    }
    let rows: Vec<_> = (0..keys.labels.len()).collect();
    let mut columns: Vec<_> = keys.cols.iter().map(|c| c.gather(&rows)).collect();
    for op in ops {
        if keys.column(op).is_ok() {
            return Err(LABEL);
        }
        columns.push(aggregate(col, &sizes, op)?);
    }
    assemble(V::List(keys.labels.to_vec()), columns)
}
