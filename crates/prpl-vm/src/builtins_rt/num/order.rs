//! Stable logical-order permutations. One index buffer is reused across lanes.
use super::{Control, DType, Error, Layout, Value, View, fault, index, reduce::number};
use std::cmp::Ordering;

fn compare(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Float(x), Value::Float(y)) => x
            .partial_cmp(y)
            .unwrap_or_else(|| x.is_nan().cmp(&y.is_nan())),
        _ => unreachable!("uniform numeric view"),
    }
}

fn reserve<T>(n: usize) -> Result<Vec<T>, Error> {
    let mut result = Vec::new();
    result.try_reserve_exact(n).map_err(|_| Error::Capacity)?;
    Ok(result)
}

fn permutation<'a>(indices: &mut Vec<usize>, n: usize, item: impl Fn(usize) -> &'a Value) {
    indices.clear();
    indices.extend(0..n);
    indices.sort_unstable_by(|&i, &j| compare(item(i), item(j)).then_with(|| i.cmp(&j)));
}

fn unique(a: &View, mut order: Vec<usize>) -> Result<Value, Error> {
    permutation(&mut order, a.layout.count(), |i| a.item(i));
    let runs = || order.chunk_by(|&i, &j| compare(a.item(i), a.item(j)).is_eq());
    let n = runs().count();
    let mut values = reserve(n)?;
    let mut counts = reserve(n)?;
    for run in runs() {
        values.push(a.item(run[0]).clone());
        counts.push(Value::Int(
            i64::try_from(run.len()).map_err(|_| Error::Overflow)?,
        ));
    }
    let vector = |v: Vec<Value>, dtype| {
        Ok::<_, Error>(
            View {
                data: v.into(),
                layout: Layout::from_shape(dtype, &[n])?,
            }
            .record(true),
        )
    };
    Ok(Value::Record(
        [
            ("values".to_owned(), vector(values, a.layout.dtype())?),
            ("counts".to_owned(), vector(counts, DType::I64)?),
        ]
        .into(),
    ))
}

fn quantile<'a>(
    q: f64,
    order: &[usize],
    item: impl Fn(usize) -> &'a Value,
) -> Result<Value, Error> {
    if matches!(item(order[order.len()-1]),Value::Float(x) if x.is_nan()) {
        return Ok(Value::Float(f64::NAN));
    }
    let last = i64::try_from(order.len() - 1).map_err(|_| Error::Capacity)?;
    let pos = q * prpl_stdlib::array::exact_float(last)?;
    // The checked probability bounds the floor between zero and the last index.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let lo = pos.floor() as usize;
    let x = number(item(order[lo]))?;
    let t = pos.fract();
    if t == 0.0 {
        return Ok(Value::Float(x));
    }
    let y = number(item(order[lo + 1]))?;
    let result = if x.partial_cmp(&y) == Some(Ordering::Equal) {
        x
    } else if !x.is_finite() || !y.is_finite() || x.is_sign_negative() != y.is_sign_negative() {
        x * (1.0 - t) + y * t
    } else {
        x + (y - x) * t
    };
    Ok(Value::Float(result))
}

struct Plan {
    layout: Layout,
    axis: usize,
    n: usize,
    q: Option<f64>,
    positions: bool,
}

impl Plan {
    fn new(a: &View, name: &str, args: &[Value]) -> Result<Self, Error> {
        let mut shape = a.layout.shape().to_vec();
        let axis = index(&args[args.len() - 1])?;
        let n = *shape.get(axis).ok_or(Error::Bounds)?;
        let positions = name == "argsort";
        let mut dtype = if positions {
            DType::I64
        } else {
            a.layout.dtype()
        };
        let mut q = None;
        if name == "quantile" {
            if n == 0 {
                return Err(Error::Empty);
            }
            let Value::Float(p) = args[1] else {
                return Err(Error::Probability);
            };
            if !(0.0..=1.0).contains(&p) {
                return Err(Error::Probability);
            }
            q = Some(p);
            shape.remove(axis);
            dtype = DType::F64;
        }
        Ok(Self {
            axis,
            n,
            layout: Layout::from_shape(dtype, &shape)?,
            q,
            positions,
        })
    }

    fn execute(self, a: &View) -> Result<Value, Error> {
        let mut out = reserve(self.layout.count())?;
        out.resize(self.layout.count(), Value::Int(0));
        if !out.is_empty() {
            let step = a.layout.shape()[self.axis + 1..].iter().product::<usize>();
            let mut permutation_buffer = reserve(self.n)?;
            for k in 0..a.layout.count() / self.n {
                let base = k / step * self.n * step + k % step;
                let item = |i| a.item(base + i * step);
                permutation(&mut permutation_buffer, self.n, item);
                if let Some(q) = self.q {
                    out[k] = quantile(q, &permutation_buffer, item)?;
                } else {
                    for (j, &i) in permutation_buffer.iter().enumerate() {
                        out[base + j * step] = if self.positions {
                            Value::Int(i64::try_from(i).map_err(|_| Error::Overflow)?)
                        } else {
                            item(i).clone()
                        };
                    }
                }
            }
        }
        Ok(View {
            data: out.into(),
            layout: self.layout,
        }
        .record(true))
    }
}

pub(super) fn build(
    name: &str,
    args: &[Value],
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    let a = View::read(&args[0]).map_err(fail)?;
    if name == "unique" {
        let n = a.layout.count();
        charge(n)?;
        charge(n.saturating_mul(2))?;
        return unique(&a, reserve(n).map_err(fail)?).map_err(fail);
    }
    let plan = Plan::new(&a, name, args).map_err(fail)?;
    charge(plan.layout.count())?;
    if plan.layout.count() > 0 {
        charge(plan.n)?;
    }
    plan.execute(&a).map_err(fail)
}
