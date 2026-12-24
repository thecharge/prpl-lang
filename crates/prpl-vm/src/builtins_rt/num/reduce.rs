//! Walk strided inputs without copying an axis into temporary storage.
use super::{Control, DType, Error, Layout, Value, View, fault, index, int};
use prpl_stdlib::array::{Reduction as Op, exact_float};
use prpl_stdlib::builtins::tree_sum_indexed;

struct Lane<'a> {
    source: &'a View,
    base: usize,
    step: usize,
    n: usize,
}

pub(super) fn number(value: &Value) -> Result<f64, Error> {
    match value {
        Value::Float(x) => Ok(*x),
        Value::Int(x) => exact_float(*x),
        _ => Err(Error::Element),
    }
}

fn prefer(x: &Value, best: &Value, minimum: bool, position: bool) -> bool {
    match (x, best) {
        (Value::Int(a), Value::Int(b)) => {
            if minimum {
                a < b
            } else {
                a > b
            }
        }
        (Value::Float(a), Value::Float(b)) => {
            if b.is_nan() {
                return false;
            }
            if a.is_nan() {
                return true;
            }
            if !position && *a == 0.0 && *b == 0.0 {
                return a.is_sign_negative() == minimum;
            }
            if minimum { a < b } else { a > b }
        }
        _ => false,
    }
}

impl Lane<'_> {
    fn at(&self, i: usize) -> &Value {
        self.source.item(self.base + i * self.step)
    }

    fn extremum(&self, op: Op) -> Result<Value, Error> {
        let minimum = matches!(op, Op::Min | Op::Argmin);
        let position = matches!(op, Op::Argmin | Op::Argmax);
        let mut best = 0;
        for i in 1..self.n {
            if prefer(self.at(i), self.at(best), minimum, position) {
                best = i;
            }
        }
        if position {
            Ok(Value::Int(
                i64::try_from(best).map_err(|_| Error::Overflow)?,
            ))
        } else {
            Ok(self.at(best).clone())
        }
    }

    fn tree(&self, center: Option<f64>) -> Result<f64, Error> {
        let mut failure = None;
        let result = tree_sum_indexed(self.n, |i| match number(self.at(i)) {
            Ok(x) => center.map_or(x, |m| {
                let diff = x - m;
                diff * diff
            }),
            Err(err) => {
                failure = Some(err);
                0.0
            }
        });
        failure.map_or(Ok(result), Err)
    }

    fn reduce(&self, op: Op, kind: DType, correction: usize) -> Result<Value, Error> {
        if matches!(op, Op::Min | Op::Max | Op::Argmin | Op::Argmax) {
            return self.extremum(op);
        }
        if kind == DType::I64 {
            let mut total = 0_i64;
            for i in 0..self.n {
                total = total
                    .checked_add(int(self.at(i))?)
                    .ok_or(Error::Arithmetic)?;
            }
            return Ok(Value::Int(total));
        }
        let total = self.tree(None)?;
        if op == Op::Sum {
            return Ok(Value::Float(total));
        }
        #[allow(clippy::cast_precision_loss)]
        let mean = total / self.n as f64;
        if op == Op::Mean {
            return Ok(Value::Float(mean));
        }
        #[allow(clippy::cast_precision_loss)]
        let var = self.tree(Some(mean))? / (self.n - correction) as f64;
        Ok(Value::Float(if op == Op::Std {
            prpl_stdlib::array::ElementOp::Sqrt.float(var, 0.0, false)?
        } else {
            var
        }))
    }

    fn prefix(&self, kind: DType, values: &mut [Value]) -> Result<(), Error> {
        let mut sum = 0_i64;
        let mut float = 0.0;
        for i in 0..self.n {
            let item = self.at(i);
            values[self.base + self.step * i] = if kind == DType::I64 {
                sum = sum.checked_add(int(item)?).ok_or(Error::Arithmetic)?;
                Value::Int(sum)
            } else {
                float += number(item)?;
                Value::Float(float)
            };
        }
        Ok(())
    }
}

fn execute(
    source: &View,
    op: Op,
    axis: usize,
    layout: Layout,
    correction: usize,
) -> Result<Value, Error> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(layout.count())
        .map_err(|_| Error::Capacity)?;
    values.resize(layout.count(), Value::Int(0));
    if layout.count() > 0 {
        let n = source.layout.shape()[axis];
        let step = source.layout.shape()[axis + 1..].iter().product::<usize>();
        let lanes = if op == Op::Cumsum {
            layout.count() / n
        } else {
            layout.count()
        };
        for k in 0..lanes {
            let lane = Lane {
                source,
                base: k / step * n * step + k % step,
                step,
                n,
            };
            if op == Op::Cumsum {
                lane.prefix(layout.dtype(), &mut values)?;
            } else {
                values[k] = lane.reduce(op, layout.dtype(), correction)?;
            }
        }
    }
    Ok(View {
        data: values.into(),
        layout,
    }
    .record(true))
}

#[test]
fn extrema_pick_zero_signs_without_changing_the_first_tie() {
    let source = View::copy(
        &Value::List(vec![Value::Float(0.0), Value::Float(-0.0)]),
        &[2],
    )
    .unwrap();
    let lane = Lane {
        source: &source,
        base: 0,
        step: 1,
        n: 2,
    };
    for (op, bits) in [(Op::Min, (-0.0f64).to_bits()), (Op::Max, 0)] {
        let Value::Float(x) = lane.extremum(op).unwrap() else {
            panic!("expected float")
        };
        assert_eq!(x.to_bits(), bits);
    }
    for op in [Op::Argmin, Op::Argmax] {
        assert_eq!(lane.extremum(op).unwrap(), Value::Int(0));
    }
    assert_eq!(lane.tree(None).unwrap().to_bits(), 0);
}

pub(super) fn build(
    op: Op,
    args: &[Value],
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    let source = View::read(&args[0]).map_err(fail)?;
    let axis = index(&args[1]).map_err(fail)?;
    let correction = args.get(2).map(int).transpose().map_err(fail)?.unwrap_or(0);
    let layout = op.plan(&source.layout, axis, correction).map_err(fail)?;
    charge(layout.count())?;
    let correction = usize::try_from(correction).map_err(|_| fail(Error::Correction))?;
    execute(&source, op, axis, layout, correction).map_err(fail)
}
