//! Numeric descriptions and calendar-aligned bins for labeled data.
use super::{
    Checked, Column, SCHEMA, V, assemble, bitmap, checked_frame, group, make_column, number, text,
};
use prpl_diag::native::ARRAY_RANGE;
use prpl_stdlib::{
    array::exact_float,
    inference::sample_moments,
    time::{self, zones},
};

const STATS: [&str; 8] = ["count", "mean", "std", "min", "25%", "50%", "75%", "max"];

pub(in crate::builtins_rt) fn quartile(x: &[f64], q: usize) -> f64 {
    let pos = (x.len() - 1) * q;
    let lo = pos / 4;
    let a = x[lo];
    let weight = [0.0, 0.25, 0.5, 0.75][pos % 4];
    if weight == 0.0 {
        return a;
    }
    let b = x[lo + 1];
    if a.is_sign_negative() == b.is_sign_negative() {
        a + (b - a) * weight
    } else {
        a * (1.0 - weight) + b * weight
    }
}

fn summary(c: Column<'_>) -> Checked<V> {
    group::dtype("mean", c)?;
    let mut x = (0..c.data.len())
        .filter(|&i| c.valid(i))
        .map(|i| group::as_float(&c.data[i]))
        .collect::<Checked<Vec<_>>>()?;
    if x.iter().any(|v| !v.is_finite()) {
        return Err(ARRAY_RANGE);
    }
    x.sort_unstable_by(f64::total_cmp);
    let n = x.len();
    let mut out = [0.0; 8];
    out[0] = exact_float(i64::try_from(n).map_err(|_| SCHEMA)?).map_err(|_| ARRAY_RANGE)?;
    if n > 0 {
        out[3] = x[0];
        out[7] = x[n - 1];
        for q in 1..=3 {
            out[q + 3] = quartile(&x, q);
        }
        out[1] = x[0];
    }
    if n > 1 {
        (out[1], out[2]) = sample_moments(&mut x).map_err(|_| ARRAY_RANGE)?;
    }
    let mask = bitmap((0..8).map(|i| match i {
        0 => true,
        2 => n > 1,
        _ => n > 0,
    }));
    Ok(make_column(
        c.name,
        "f64",
        V::List(out.into_iter().map(V::Float).collect()),
        mask,
    ))
}

pub(super) fn describe(args: &[V]) -> Checked<V> {
    let table = checked_frame(&args[0])?;
    let cols = table.select(&args[1])?;
    if cols.is_empty() {
        return Err(SCHEMA);
    }
    let labels = STATS.iter().map(|s| V::Text((*s).to_string())).collect();
    assemble(
        V::List(labels),
        cols.into_iter().map(summary).collect::<Checked<_>>()?,
    )
}

const HOUR: i64 = 3_600_000;

#[derive(Clone, Copy)]
enum Unit {
    Hour { zone: zones::Timeline, origin: i64 },
    Day,
    Month,
}

impl Unit {
    fn new(name: &str, zone: zones::Timeline, ts: Column<'_>) -> Checked<Self> {
        match name {
            "hour" => {
                let mut first = i64::MAX;
                for (i, v) in ts.data.iter().enumerate() {
                    if ts.valid(i) {
                        first = first.min(number(v)?);
                    }
                }
                let origin = if ts.data.is_empty() {
                    0
                } else {
                    i64::from(zones::offset(first, zone)?) * 1000
                };
                Ok(Self::Hour { zone, origin })
            }
            "day" => Ok(Self::Day),
            "month" => Ok(Self::Month),
            _ => Err(SCHEMA),
        }
    }

    fn bucket(self, ms: i64, wall: i64) -> i64 {
        let day = wall.div_euclid(86_400_000);
        match self {
            Self::Hour { origin, .. } => (ms + origin).div_euclid(HOUR),
            Self::Day => day,
            Self::Month => {
                let (year, m, _) = time::civil_from_days(day);
                year * 12 + i64::from(m) - 1
            }
        }
    }

    fn label(self, bin: i64) -> Checked<String> {
        match self {
            Self::Hour { zone, origin } => {
                let start = bin * HOUR - origin;
                let east = zones::offset(start.max(0), zone)?;
                if east % 60 != 0 {
                    return Err(prpl_diag::native::LOSSY_TIME_CONVERSION);
                }
                let date = time::parts_from_unix_ms(start + i64::from(east) * 1000);
                let sign = if east < 0 { '-' } else { '+' };
                Ok(format!(
                    "{:04}-{:02}-{:02}T{:02}:{:02}{sign}{:02}:{:02}",
                    date.year,
                    date.month,
                    date.day,
                    date.hour,
                    date.minute,
                    east.abs() / 3600,
                    east.abs() / 60 % 60
                ))
            }
            Self::Month => Ok(format!("{:04}-{:02}", bin / 12, bin % 12 + 1)),
            Self::Day => {
                let (y, m, d) = time::civil_from_days(bin);
                Ok(format!("{y:04}-{m:02}-{d:02}"))
            }
        }
    }
}

pub(super) struct Calendar<'a> {
    data: Column<'a>,
    op: &'a str,
    dtype: &'static str,
    unit: Unit,
    items: Vec<(i64, i64, usize)>,
}
impl<'a> Calendar<'a> {
    pub(super) fn read(args: &'a [V]) -> Checked<Self> {
        let frame = checked_frame(&args[0])?;
        let ts = frame.column(text(&args[1])?)?;
        let data = frame.column(text(&args[2])?)?;
        if ts.dtype != "i64" || (0..ts.data.len()).any(|i| !ts.valid(i)) {
            return Err(SCHEMA);
        }
        let zone = zones::timeline(text(&args[4])?)?;
        let unit = Unit::new(text(&args[3])?, zone, ts)?;
        let op = text(&args[5])?;
        let dtype = group::dtype(op, data)?;
        let items = bins(ts, zone, unit)?;
        Ok(Self {
            data,
            op,
            dtype,
            unit,
            items,
        })
    }

    pub(super) fn bytes(&self) -> u64 {
        let (Some(first), Some(last)) = (self.items.first(), self.items.last()) else {
            return 0;
        };
        let count = (last.0 - first.0 + 1).unsigned_abs();
        let stride = u64::try_from(2 * size_of::<V>() + 32).unwrap_or(u64::MAX);
        count.saturating_mul(stride)
    }

    pub(super) fn result(self) -> Checked<V> {
        let Self {
            data,
            op,
            dtype,
            unit,
            items,
        } = self;
        let mut samples = Vec::new();
        let positions = items.iter().map(|x| x.2).collect::<Vec<_>>();
        let ordered = data.gather(&positions);
        let col = Column::read(&ordered, items.len())?;
        let (mut labels, mut values, mut flags) = (Vec::new(), Vec::new(), Vec::new());
        if let (Some(first), Some(last)) = (items.first(), items.last()) {
            let mut start = 0;
            for bin in first.0..=last.0 {
                let end = start + items[start..].partition_point(|x| x.0 == bin);
                let (value, valid) = group::reduce_into(col, start..end, op, dtype, &mut samples)?;
                labels.push(V::Text(unit.label(bin)?));
                values.push(value);
                flags.push(valid);
                start = end;
            }
        }
        let out = make_column(data.name, dtype, V::List(values), bitmap(flags.into_iter()));
        assemble(V::List(labels), vec![out])
    }
}

fn bins(ts: Column<'_>, zone: zones::Timeline, unit: Unit) -> Checked<Vec<(i64, i64, usize)>> {
    let mut items = Vec::with_capacity(ts.data.len());
    for (i, v) in ts.data.iter().enumerate() {
        let ms = number(v)?;
        items.push((unit.bucket(ms, zones::local(ms, zone)?), ms, i));
    }
    items.sort_unstable();
    Ok(items)
}
