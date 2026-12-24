//! Hosted dense constructors preflight shape and memory before materialization.
use super::{Control, DType, Error, Layout, Value, View, axes, fault, index, int};
use prpl_stdlib::array::{IntegerRange, Linspace};

pub(super) fn filled(layout: Layout, value: &Value) -> Result<View, Error> {
    let mut data = Vec::new();
    data.try_reserve_exact(layout.count())
        .map_err(|_| Error::Capacity)?;
    data.resize(layout.count(), value.clone());
    Ok(View {
        data: data.into(),
        layout,
    })
}

fn rectangle(rows: usize, cols: usize, dtype: DType) -> Result<Layout, Error> {
    let count = rows.checked_mul(cols).ok_or(Error::Overflow)?;
    Layout::dense(dtype, count, &[rows, cols])
}

fn diagonal(source: Option<&View>, layout: Layout, offset: i64) -> Result<View, Error> {
    let (zero, one) = if layout.dtype() == DType::F64 {
        (Value::Float(0.0), Value::Float(1.0))
    } else {
        (Value::Int(0), Value::Int(1))
    };
    let mut result = filled(layout, &zero)?;
    let [rows, cols] = result.layout.shape() else {
        return Err(Error::Shape);
    };
    let shift = usize::try_from(offset.unsigned_abs()).map_err(|_| Error::Overflow)?;
    let (row, col) = if offset > 0 { (0, shift) } else { (shift, 0) };
    let values = std::sync::Arc::get_mut(&mut result.data).expect("newly allocated owner");
    for i in 0..(rows - row).min(cols - col) {
        let item = if let Some(view) = source {
            &view.data[view.layout.flat_index(i).ok_or(Error::Bounds)?]
        } else {
            &one
        };
        values[(i + row) * cols + i + col] = item.clone();
    }
    Ok(result)
}

fn grid(mut x: View, mut y: View, order: &str) -> Result<Value, Error> {
    if x.layout.shape().len() != 1 || y.layout.shape().len() != 1 {
        return Err(Error::Shape);
    }
    let (nx, ny) = (x.layout.count(), y.layout.count());
    let (sx, sy) = (x.layout.strides()[0], y.layout.strides()[0]);
    let (shape, xs, ys) = match order {
        "xy" => ([ny, nx], [0, sx], [sy, 0]),
        "ij" => ([nx, ny], [sx, 0], [0, sy]),
        _ => return Err(Error::Parameters),
    };
    x.layout = Layout::checked(
        x.layout.dtype(),
        x.data.len(),
        x.layout.offset(),
        &shape,
        &xs,
    )?;
    y.layout = Layout::checked(
        y.layout.dtype(),
        y.data.len(),
        y.layout.offset(),
        &shape,
        &ys,
    )?;
    Ok(Value::Record(
        [
            ("x".to_owned(), x.record(false)),
            ("y".to_owned(), y.record(false)),
        ]
        .into(),
    ))
}

fn sequence(
    values: impl ExactSizeIterator<Item = Value>,
    dtype: DType,
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let n = values.len();
    let fail = |e| fault(e, line);
    let layout = Layout::dense(dtype, n, &[n]).map_err(fail)?;
    charge(n)?;
    let mut data = Vec::new();
    data.try_reserve_exact(n)
        .map_err(|_| fail(Error::Capacity))?;
    data.extend(values);
    Ok(View {
        data: data.into(),
        layout,
    }
    .record(true))
}

fn zero_layout(input: &Value) -> Result<Layout, Error> {
    let shape = axes::<usize>(input)?;
    let n = if shape.contains(&0) {
        0
    } else {
        shape
            .iter()
            .try_fold(1_usize, |n, &k| n.checked_mul(k))
            .ok_or(Error::Overflow)?
    };
    Layout::dense(DType::F64, n, &shape)
}

fn matrix(func: &str, args: &[Value]) -> Result<(Layout, Option<View>, i64), Error> {
    match func {
        "eye" => Ok((
            rectangle(index(&args[0])?, index(&args[1])?, DType::F64)?,
            None,
            0,
        )),
        "zeros" => Ok((zero_layout(&args[0])?, None, 0)),
        _ => {
            let v = View::read(&args[0])?;
            if v.layout.shape().len() != 1 {
                return Err(Error::Shape);
            }
            let offset = int(&args[1])?;
            let shift = usize::try_from(offset.unsigned_abs()).map_err(|_| Error::Overflow)?;
            let side = v.layout.count().checked_add(shift).ok_or(Error::Overflow)?;
            Ok((rectangle(side, side, v.layout.dtype())?, Some(v), offset))
        }
    }
}

pub(super) fn build(
    func: &str,
    args: &[Value],
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    match (func, args) {
        ("arange", [Value::Int(a), Value::Int(b), Value::Int(step)]) => {
            let iter = IntegerRange::new(*a, *b, *step).map_err(fail)?;
            sequence(iter.map(Value::Int), DType::I64, line, charge)
        }
        (
            "linspace",
            [
                Value::Float(a),
                Value::Float(b),
                Value::Int(n),
                Value::Bool(endpoint),
            ],
        ) => {
            let iter = Linspace::new(*a, *b, *n, *endpoint).map_err(fail)?;
            sequence(iter.map(Value::Float), DType::F64, line, charge)
        }
        ("meshgrid", [x, y, Value::Text(order) | Value::JsonText(order)]) => grid(
            View::read(x).map_err(fail)?,
            View::read(y).map_err(fail)?,
            order,
        )
        .map_err(fail),
        ("eye" | "diag" | "zeros", _) => {
            let (layout, source, offset) = matrix(func, args).map_err(fail)?;
            charge(layout.count())?;
            let view = if func == "zeros" {
                filled(layout, &Value::Float(0.0))
            } else {
                diagonal(source.as_ref(), layout, offset)
            };
            Ok(view.map_err(fail)?.record(true))
        }
        _ => Err(fail(Error::Element)),
    }
}
