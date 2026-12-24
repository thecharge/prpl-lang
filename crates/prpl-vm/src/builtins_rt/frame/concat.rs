//! Row concatenation aligns schemas by name. Missing values retain typed placeholders.
use super::{Checked, Frame, SCHEMA, V, assemble, bitmap, kind, make_column};

pub(super) fn placeholder(dtype: &str) -> V {
    match dtype {
        "i32" | "i64" => V::Int(0),
        "f64" => V::Float(0.0),
        "bool" => V::Bool(false),
        "text" => V::Text(String::new()),
        _ => unreachable!(),
    }
}
fn append_column(name: &str, left: &Frame<'_>, right: &Frame<'_>, len: usize) -> Checked<V> {
    let a = left.column(name).ok();
    let b = right.column(name).ok();
    let dtype = a.or(b).ok_or(SCHEMA)?.dtype;
    if b.is_some_and(|col| col.dtype != dtype) {
        return Err(SCHEMA);
    }
    let mut data = Vec::with_capacity(len);
    for (col, n) in [(a, left.labels.len()), (b, right.labels.len())] {
        if let Some(col) = col {
            data.extend_from_slice(col.data);
        } else {
            data.extend(std::iter::repeat_n(placeholder(dtype), n));
        }
    }
    let valid = bitmap((0..len).map(|i| {
        if i < left.labels.len() {
            a.is_some_and(|c| c.valid(i))
        } else {
            b.is_some_and(|c| c.valid(i - left.labels.len()))
        }
    }));
    Ok(make_column(name, dtype, V::List(data), valid))
}
pub(super) fn concat(a: &Frame<'_>, b: &Frame<'_>) -> Checked<V> {
    if let (Some(x), Some(y)) = (a.labels.first(), b.labels.first())
        && kind(x)? != kind(y)?
    {
        return Err(SCHEMA);
    }
    let len = a.labels.len().checked_add(b.labels.len()).ok_or(SCHEMA)?;
    if len > isize::MAX.unsigned_abs() / size_of::<V>() {
        return Err(SCHEMA);
    }
    let extra = b.cols.iter().filter(|c| a.column(c.name).is_err());
    let cols = a
        .cols
        .iter()
        .chain(extra)
        .map(|c| append_column(c.name, a, b, len))
        .collect::<Checked<_>>()?;
    let labels = a.labels.iter().chain(b.labels).cloned().collect();
    assemble(V::List(labels), cols)
}
