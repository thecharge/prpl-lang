//! Sorted axes for pivots and column-major order for unpivoting.
use super::{
    Checked, Column, LABEL, SCHEMA, V, assemble, bitmap, checked_frame, concat, group, make_column,
    order, text,
};

pub(super) enum Plan<'a> {
    Melt {
        ids: Vec<Column<'a>>,
        values: Vec<Column<'a>>,
        rows: usize,
    },
    Pivot {
        labels: Vec<V>,
        keys: Column<'a>,
        values: Column<'a>,
        op: &'a str,
        slots: Vec<usize>,
        positions: Vec<usize>,
        width: usize,
    },
}

impl<'a> Plan<'a> {
    pub(super) fn read(method: &str, args: &'a [V]) -> Checked<Self> {
        let t = checked_frame(&args[0])?;
        if method == "melt" {
            return Self::stack(&t, args);
        }
        Self::pivot(&t, args)
    }

    fn stack(t: &super::Frame<'a>, args: &'a [V]) -> Checked<Self> {
        let ids = t.select(&args[1])?;
        let values = t.select(&args[2])?;
        if ids.iter().any(|id| {
            matches!(id.name, "variable" | "value") || values.iter().any(|v| id.name == v.name)
        }) {
            return Err(LABEL);
        }
        if values.is_empty() || values.iter().any(|v| v.dtype != values[0].dtype) {
            return Err(SCHEMA);
        }
        let rows = values.len().checked_mul(t.labels.len()).ok_or(SCHEMA)?;
        Ok(Self::Melt { ids, values, rows })
    }
    fn pivot(t: &super::Frame<'a>, args: &'a [V]) -> Checked<Self> {
        let index = t.column(text(&args[1])?)?;
        let keys = t.column(text(&args[2])?)?;
        let values = t.column(text(&args[3])?)?;
        let op = text(&args[4])?;
        group::dtype(op, values)?;
        if !matches!(index.dtype, "i32" | "i64" | "text") || keys.dtype != "text" {
            return Err(SCHEMA);
        }
        let mut positions: Vec<_> = (0..t.labels.len())
            .filter(|&i| index.valid(i) && keys.valid(i))
            .collect();
        positions.sort_unstable_by(|&a, &b| order::compare(&index.data[a], &index.data[b]));
        let mut slots = vec![0; t.labels.len()];
        let mut labels = Vec::new();
        for run in positions.chunk_by(|&a, &b| index.data[a] == index.data[b]) {
            for &i in run {
                slots[i] = labels.len();
            }
            labels.push(index.data[run[0]].clone());
        }
        positions
            .sort_unstable_by(|&a, &b| order::order(&[keys, index], a, b, true).then(a.cmp(&b)));
        let width = positions
            .chunk_by(|&a, &b| keys.data[a] == keys.data[b])
            .count();
        Ok(Self::Pivot {
            labels,
            keys,
            values,
            op,
            slots,
            positions,
            width,
        })
    }

    pub(super) fn bytes(&self) -> Checked<u64> {
        let (height, width) = match self {
            Self::Melt { rows, ids, .. } => (*rows, ids.len() + 2),
            Self::Pivot { labels, width, .. } => (labels.len(), *width),
        };
        let row = (width + 1).saturating_mul(size_of::<V>() + 1);
        let bytes = height.checked_mul(row).ok_or(SCHEMA)?;
        isize::try_from(bytes).map_err(|_| SCHEMA)?;
        u64::try_from(bytes).map_err(|_| SCHEMA)
    }

    pub(super) fn result(self) -> Checked<V> {
        match self {
            Self::Melt { ids, values, rows } => melt(&ids, &values, rows),
            Self::Pivot {
                labels,
                keys,
                values,
                op,
                slots,
                positions,
                ..
            } => {
                let ordered = values.gather(&positions);
                let col = Column::read(&ordered, positions.len())?;
                let mut out = Vec::new();
                let mut start = 0;
                for run in positions.chunk_by(|&a, &b| keys.data[a] == keys.data[b]) {
                    let name = text(&keys.data[run[0]])?;
                    let target = run.iter().map(|&i| slots[i]).collect::<Vec<_>>();
                    out.push(pivot_column(name, labels.len(), col, op, &target, start)?);
                    start += run.len();
                }
                assemble(V::List(labels), out)
            }
        }
    }
}

fn pivot_column(
    name: &str,
    n: usize,
    col: Column<'_>,
    op: &str,
    target: &[usize],
    mut start: usize,
) -> Checked<V> {
    let dtype = group::dtype(op, col)?;
    let mut values = vec![concat::placeholder(dtype); n];
    let mut present = vec![false; n];
    for cell in target.chunk_by(|a, b| a == b) {
        let end = start + cell.len();
        (values[cell[0]], present[cell[0]]) = group::reduce(col, start..end, op, dtype)?;
        start = end;
    }
    Ok(make_column(
        name,
        dtype,
        V::List(values),
        bitmap(present.into_iter()),
    ))
}

fn melt(ids: &[Column<'_>], values: &[Column<'_>], n: usize) -> Checked<V> {
    let labels = (0..n)
        .map(|i| i64::try_from(i).map(V::Int).map_err(|_| SCHEMA))
        .collect::<Checked<_>>()?;
    let height = values[0].data.len();
    let rows: Vec<_> = (0..height).cycle().take(n).collect();
    let mut out: Vec<_> = ids.iter().map(|id| id.gather(&rows)).collect();
    let mut keys = Vec::with_capacity(n);
    let mut data = Vec::with_capacity(n);
    for v in values {
        keys.extend(std::iter::repeat_with(|| V::Text(v.name.to_owned())).take(height));
        data.extend_from_slice(v.data);
    }
    let valid = values
        .iter()
        .flat_map(|v| (0..height).map(move |i| v.valid(i)));
    out.push(make_column(
        "variable",
        "text",
        V::List(keys),
        bitmap(std::iter::repeat_n(true, n)),
    ));
    out.push(make_column(
        "value",
        values[0].dtype,
        V::List(data),
        bitmap(valid),
    ));
    assemble(V::List(labels), out)
}
