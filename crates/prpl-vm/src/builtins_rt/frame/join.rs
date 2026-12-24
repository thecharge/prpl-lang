//! Stable range joins. Determine multiplicity before reserving the result.
use super::concat::placeholder;
use super::order::compare;
use super::{
    Checked, Column, Frame, LABEL, SCHEMA, V, assemble, bitmap, checked_frame, kind, make_column,
    text,
};
use std::cmp::Ordering;
use std::ops::Range;

struct Keys<'a> {
    labels: &'a [V],
    cols: Vec<Column<'a>>,
}
impl<'a> Keys<'a> {
    fn new(frame: &Frame<'a>, on: Option<&V>) -> Checked<Self> {
        let cols = match on {
            None => vec![],
            Some(keys) => frame.select(keys)?,
        };
        if on.is_some() && cols.is_empty() {
            return Err(SCHEMA);
        }
        Ok(Self {
            labels: frame.labels,
            cols,
        })
    }
    fn check(&self, other: &Self) -> Checked<()> {
        if self.cols.is_empty() {
            if let (Some(a), Some(b)) = (self.labels.first(), other.labels.first())
                && kind(a)? != kind(b)?
            {
                return Err(SCHEMA);
            }
        } else if self
            .cols
            .iter()
            .zip(&other.cols)
            .any(|(a, b)| a.dtype != b.dtype)
        {
            return Err(SCHEMA);
        }
        Ok(())
    }
    fn cmp(&self, i: usize, other: &Self, j: usize) -> Ordering {
        if self.cols.is_empty() {
            return compare(&self.labels[i], &other.labels[j]);
        }
        for (x, y) in self.cols.iter().zip(&other.cols) {
            let cmp = match (x.valid(i), y.valid(j)) {
                (true, true) => compare(&x.data[i], &y.data[j]),
                (false, false) => Ordering::Equal,
                (false, true) => Ordering::Greater,
                (true, false) => Ordering::Less,
            };
            if !cmp.is_eq() {
                return cmp;
            }
        }
        Ordering::Equal
    }
}
#[cfg(test)]
mod strategies;

type Pair = (Option<usize>, Option<usize>);
struct Plan {
    order: Vec<usize>,
    spans: Vec<Range<usize>>,
    unmatched: Vec<usize>,
    count: usize,
    right: bool,
    inner: bool,
}
fn ascending(keys: &Keys<'_>) -> bool {
    (1..keys.labels.len()).all(|i| !keys.cmp(i - 1, keys, i).is_gt())
}

fn ranges(outer: &Keys<'_>, lookup: &Keys<'_>, sorted: bool) -> (Vec<usize>, Vec<Range<usize>>) {
    let mut order: Vec<_> = (0..lookup.labels.len()).collect();
    if !sorted {
        order.sort_unstable_by(|&i, &j| lookup.cmp(i, lookup, j).then(i.cmp(&j)));
    }
    let mut spans = Vec::with_capacity(outer.labels.len());
    let mut run = 0..0;
    for i in 0..outer.labels.len() {
        if sorted {
            if i == 0 || !outer.cmp(i - 1, outer, i).is_eq() {
                run = next_run(outer, i, lookup, run.end);
            }
        } else {
            let lower = order.partition_point(|&j| lookup.cmp(j, outer, i).is_lt());
            let upper = order.partition_point(|&j| !lookup.cmp(j, outer, i).is_gt());
            run = lower..upper;
        }
        spans.push(run.clone());
    }
    (order, spans)
}

fn next_run(outer: &Keys<'_>, row: usize, lookup: &Keys<'_>, mut cursor: usize) -> Range<usize> {
    while cursor < lookup.labels.len() && lookup.cmp(cursor, outer, row).is_lt() {
        cursor += 1;
    }
    let start = cursor;
    while cursor < lookup.labels.len() && lookup.cmp(cursor, outer, row).is_eq() {
        cursor += 1;
    }
    start..cursor
}

impl Plan {
    fn new(a: &Keys<'_>, b: &Keys<'_>, mode: &str) -> Checked<Self> {
        if !matches!(mode, "inner" | "left" | "right" | "outer") {
            return Err(SCHEMA);
        }
        let right = mode == "right";
        let inner = mode == "inner";
        let (outer, lookup) = if right { (b, a) } else { (a, b) };
        let sorted = ascending(outer) && ascending(lookup);
        let (order, spans) = ranges(outer, lookup, sorted);
        Self::from_ranges(order, spans, right, inner, mode == "outer")
    }

    fn from_ranges(
        order: Vec<usize>,
        spans: Vec<Range<usize>>,
        right: bool,
        inner: bool,
        full: bool,
    ) -> Checked<Self> {
        let mut count = 0usize;
        let mut hit = vec![false; if full { order.len() } else { 0 }];
        for span in &spans {
            let (lower, upper) = (span.start, span.end);
            count = count
                .checked_add((upper - lower).max(usize::from(!inner)))
                .ok_or(SCHEMA)?;
            if full && lower < upper && !hit[order[lower]] {
                for &j in &order[lower..upper] {
                    hit[j] = true;
                }
            }
        }
        let unmatched: Vec<_> = (0..hit.len()).filter(|&j| !hit[j]).collect();
        count = count.checked_add(unmatched.len()).ok_or(SCHEMA)?;
        Ok(Self {
            order,
            spans,
            unmatched,
            count,
            right,
            inner,
        })
    }
    fn pairs(self) -> Checked<Vec<Pair>> {
        let mut rows = Vec::new();
        rows.try_reserve_exact(self.count).map_err(|_| SCHEMA)?;
        for (i, span) in self.spans.into_iter().enumerate() {
            if span.is_empty() && !self.inner {
                rows.push(if self.right {
                    (None, Some(i))
                } else {
                    (Some(i), None)
                });
            }
            for &j in &self.order[span] {
                rows.push(if self.right {
                    (Some(j), Some(i))
                } else {
                    (Some(i), Some(j))
                });
            }
        }
        rows.extend(self.unmatched.into_iter().map(|j| (None, Some(j))));
        Ok(rows)
    }
}
fn project(left: Option<Column<'_>>, right: Option<Column<'_>>, pairs: &[Pair]) -> Checked<V> {
    let col = left.or(right).ok_or(SCHEMA)?;
    let mut data = Vec::with_capacity(pairs.len());
    let mut present = Vec::with_capacity(pairs.len());
    for &(i, j) in pairs {
        if let Some((source, k)) = left.zip(i).or(right.zip(j)) {
            present.push(source.valid(k));
            data.push(source.data[k].clone());
        } else {
            present.push(false);
            data.push(placeholder(col.dtype));
        }
    }
    Ok(make_column(
        col.name,
        col.dtype,
        V::List(data),
        bitmap(present.into_iter()),
    ))
}

pub(super) struct Join<'a> {
    left: Frame<'a>,
    right: Frame<'a>,
    index: bool,
    plan: Plan,
}
impl<'a> Join<'a> {
    pub(super) fn read(args: &'a [V]) -> Checked<Self> {
        let left = checked_frame(&args[0])?;
        let right = checked_frame(&args[1])?;
        let on = (args.len() == 4).then_some(&args[2]);
        let a = Keys::new(&left, on)?;
        let b = Keys::new(&right, on)?;
        a.check(&b)?;
        for col in &left.cols {
            if right.column(col.name).is_ok() && !a.cols.iter().any(|key| key.name == col.name) {
                return Err(LABEL);
            }
        }
        let plan = Plan::new(&a, &b, text(&args[args.len() - 1])?)?;
        Ok(Self {
            left,
            right,
            index: on.is_none(),
            plan,
        })
    }
    pub(super) fn bytes(&self) -> Checked<u64> {
        let width = self
            .left
            .cols
            .len()
            .saturating_add(self.right.cols.len())
            .saturating_add(1);
        let row = width
            .saturating_mul(size_of::<V>())
            .saturating_add(size_of::<Pair>());
        let bytes = self.plan.count.checked_mul(row).ok_or(SCHEMA)?;
        if bytes > isize::MAX.unsigned_abs() - 1 {
            return Err(SCHEMA);
        }
        u64::try_from(bytes).map_err(|_| SCHEMA)
    }
    pub(super) fn result(self) -> Checked<V> {
        let pairs = self.plan.pairs()?;
        let mut labels = Vec::with_capacity(pairs.len());
        for (n, &(i, j)) in (0i64..).zip(&pairs) {
            let label = if self.index {
                i.map(|k| &self.left.labels[k])
                    .or_else(|| j.map(|k| &self.right.labels[k]))
                    .ok_or(SCHEMA)?
                    .clone()
            } else {
                V::Int(n)
            };
            labels.push(label);
        }
        let mut cols = Vec::new();
        for &col in &self.left.cols {
            cols.push(project(
                Some(col),
                self.right.column(col.name).ok(),
                &pairs,
            )?);
        }
        for &col in &self.right.cols {
            if self.left.column(col.name).is_err() {
                cols.push(project(None, Some(col), &pairs)?);
            }
        }
        assemble(V::List(labels), cols)
    }
}
