//! Operations on stable permutations. Equal keys retain the input position.
use super::{Checked, Column, Frame, SCHEMA, V, assemble, bitmap, index, kind, make_column, text};
use std::cmp::{Ordering, Reverse};

pub(super) fn positions(labels: &V, key: &V) -> Checked<V> {
    let labels = index(labels)?;
    if !matches!(kind(key)?, "i64" | "text") || labels.first().is_some_and(|v| kind(v) != kind(key))
    {
        return Err(SCHEMA);
    }
    Ok(V::List(
        (0i64..)
            .zip(labels)
            .filter_map(|(i, v)| (v == key).then_some(V::Int(i)))
            .collect(),
    ))
}

pub(super) fn compare(a: &V, b: &V) -> Ordering {
    match (a, b) {
        (V::Int(x), V::Int(y)) => x.cmp(y),
        (V::Text(x) | V::JsonText(x), V::Text(y) | V::JsonText(y)) => x.cmp(y),
        (V::Bool(x), V::Bool(y)) => x.cmp(y),
        (V::Float(x), V::Float(y)) => x
            .partial_cmp(y)
            .unwrap_or_else(|| x.is_nan().cmp(&y.is_nan())),
        _ => unreachable!(),
    }
}
pub(super) fn order(cols: &[Column<'_>], a: usize, b: usize, asc: bool) -> Ordering {
    for c in cols {
        match (c.valid(a), c.valid(b)) {
            (false, false) => continue,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            (true, true) => {}
        }
        let cmp = compare(&c.data[a], &c.data[b]);
        if cmp != Ordering::Equal {
            return if asc { cmp } else { cmp.reverse() };
        }
    }
    Ordering::Equal
}

pub(super) fn flag(v: &V) -> Checked<bool> {
    if let V::Bool(value) = v {
        Ok(*value)
    } else {
        Err(SCHEMA)
    }
}

fn groups(
    keys: &[Column<'_>],
    rows: &[usize],
    keep: &str,
    include_null: bool,
) -> Checked<Vec<(usize, usize)>> {
    if keys.is_empty() || !matches!(keep, "first" | "last" | "none") {
        return Err(SCHEMA);
    }
    let mut result = Vec::new();
    for run in rows.chunk_by(|&a, &b| order(keys, a, b, true) == Ordering::Equal) {
        if (!include_null && !keys[0].valid(run[0])) || (keep == "none" && run.len() > 1) {
            continue;
        }
        let pos = if keep == "last" {
            run[run.len() - 1]
        } else {
            run[0]
        };
        result.push((pos, run.len()));
    }
    Ok(result)
}
impl Frame<'_> {
    pub(super) fn ordered(&self, op: &str, args: &[V]) -> Checked<V> {
        let keys = if op == "drop_duplicates" {
            self.select(&args[1])?
        } else {
            vec![self.column(text(&args[1])?)?]
        };
        let asc = op != "sort_values" || flag(&args[2])?;
        let mut rows: Vec<_> = (0..self.labels.len()).collect();
        rows.sort_unstable_by(|&a, &b| order(&keys, a, b, asc).then(a.cmp(&b)));
        if op == "sort_values" {
            return self.gather_ordered(&self.cols, &rows);
        }
        let keep = if op == "drop_duplicates" {
            text(&args[2])?
        } else {
            "first"
        };
        let include = op != "value_counts" || flag(&args[2])?;
        let mut runs = groups(&keys, &rows, keep, include)?;
        if op == "value_counts" {
            runs.sort_unstable_by_key(|&(i, n)| (Reverse(n), i));
            return self.frequencies(keys[0], &runs);
        }
        rows.clear();
        rows.extend(runs.into_iter().map(|(i, _)| i));
        rows.sort_unstable();
        self.gather_ordered(if op == "unique" { &keys } else { &self.cols }, &rows)
    }

    pub(super) fn gather_ordered(&self, cols: &[Column<'_>], rows: &[usize]) -> Checked<V> {
        let index = V::List(rows.iter().map(|&i| self.labels[i].clone()).collect());
        assemble(index, cols.iter().map(|col| col.gather(rows)).collect())
    }

    fn frequencies(&self, mut col: Column<'_>, runs: &[(usize, usize)]) -> Checked<V> {
        col.name = "value";
        let rows: Vec<_> = runs.iter().map(|&(i, _)| i).collect();
        let counts = runs
            .iter()
            .map(|&(_, n)| i64::try_from(n).map(V::Int).map_err(|_| SCHEMA))
            .collect::<Checked<_>>()?;
        let count = make_column(
            "count",
            "i64",
            V::List(counts),
            bitmap(rows.iter().map(|_| true)),
        );
        let index = V::List(rows.iter().map(|&i| self.labels[i].clone()).collect());
        assemble(index, vec![col.gather(&rows), count])
    }
}
