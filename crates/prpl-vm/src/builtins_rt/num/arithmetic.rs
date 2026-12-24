//! Elementwise hosted operations. Broadcast through strides, never by repeating input data.
use super::{Control, DType, Error, Layout, MAX_RANK, Value, View, fault, index, list, width};
use prpl_stdlib::array::ElementOp;

impl View {
    fn operand(value: &Value) -> Result<Self, Error> {
        let kind = match value {
            Value::Int(_) => DType::I64,
            Value::Float(_) => DType::F64,
            _ => return Self::read(value),
        };
        Ok(Self {
            data: [value.clone()].into(),
            layout: Layout::dense(kind, 1, &[])?,
        })
    }

    pub(super) fn item(&self, i: usize) -> &Value {
        let slot = self
            .layout
            .flat_index(i)
            .expect("position inside checked layout");
        &self.data[slot]
    }
}

pub(super) fn expand(shape: &mut Vec<usize>, other: &[usize]) -> Result<(), Error> {
    if shape.len() < other.len() {
        let mut next = vec![1; other.len() - shape.len()];
        next.append(shape);
        *shape = next;
    }
    for (n, &m) in shape.iter_mut().rev().zip(other.iter().rev()) {
        if *n == 1 {
            *n = m;
        } else if m != 1 && *n != m {
            return Err(Error::Shape);
        }
    }
    Ok(())
}

fn common(args: &[Value], left: &View, right: &View) -> Result<DType, Error> {
    let a = left.layout.dtype();
    let b = right.layout.dtype();
    if a == b {
        return Ok(a);
    }
    if !matches!(args[0], Value::Record(_)) {
        width::validate(&left.data, b)?;
        return Ok(b);
    }
    if !matches!(args[1], Value::Record(_)) {
        width::validate(&right.data, a)?;
        return Ok(a);
    }
    Err(Error::Range)
}

struct Pair<'a> {
    left: View,
    right: View,
    flags: Option<&'a [Value]>,
    output: Layout,
}

impl<'a> Pair<'a> {
    fn plan(op: ElementOp, args: &'a [Value]) -> Result<Self, Error> {
        let (flags, operands) = if op == ElementOp::Where {
            let flags = list(&args[0])?;
            if !flags.iter().all(|v| matches!(v, Value::Bool(_))) {
                return Err(Error::Element);
            }
            (Some(flags), &args[1..])
        } else {
            (None, args)
        };
        let mut left = View::operand(&operands[0])?;
        let mut right = View::operand(&operands[1])?;
        let mut shape = left.layout.shape().to_vec();
        expand(&mut shape, right.layout.shape())?;
        if let Some(items) = flags {
            expand(&mut shape, &[items.len()])?;
        }
        let dtype = if op == ElementOp::Divide {
            DType::F64
        } else {
            common(operands, &left, &right)?
        };
        left.layout = left.layout.broadcast_to(&shape)?;
        right.layout = right.layout.broadcast_to(&shape)?;
        Ok(Self {
            left,
            right,
            flags,
            output: Layout::from_shape(dtype, &shape)?,
        })
    }

    fn at(&self, op: ElementOp, i: usize) -> Result<Value, Error> {
        if let Some(flags) = self.flags {
            let yes = matches!(flags[i % flags.len()], Value::Bool(true));
            return Ok(if yes {
                self.left.item(i)
            } else {
                self.right.item(i)
            }
            .clone());
        }
        let x = self.left.item(i);
        let y = self.right.item(i);
        if op == ElementOp::Divide {
            return op.float(exact(x)?, exact(y)?, false).map(Value::Float);
        }
        compute(op, x, y, self.output.dtype())
    }
}

fn exact(value: &Value) -> Result<f64, Error> {
    match value {
        Value::Float(v) => Ok(*v),
        Value::Int(n) => prpl_stdlib::array::exact_float(*n),
        _ => Err(Error::Element),
    }
}

fn compute(op: ElementOp, x: &Value, y: &Value, dtype: DType) -> Result<Value, Error> {
    let result = match (x, y) {
        (Value::Int(a), Value::Int(b)) => Value::Int(op.integer(*a, *b)?),
        (Value::Float(a), Value::Float(b)) => {
            Value::Float(op.float(*a, *b, dtype == DType::F32)?)
        }
        _ => return Err(Error::Element),
    };
    if matches!(result, Value::Int(_)) {
        width::validate(std::slice::from_ref(&result), dtype).map_err(|_| Error::Arithmetic)?;
    }
    Ok(result)
}

fn clip(v: &Value, lo: &Value, hi: &Value) -> Result<Value, Error> {
    match (v, lo, hi) {
        (Value::Int(n), Value::Int(a), Value::Int(b)) if a <= b => {
            Ok(Value::Int((*n).clamp(*a, *b)))
        }
        (Value::Float(n), Value::Float(a), Value::Float(b)) if a <= b => {
            Ok(Value::Float(n.clamp(*a, *b)))
        }
        _ => Err(Error::Parameters),
    }
}

fn collect(
    output: Layout,
    mut at: impl FnMut(usize) -> Result<Value, Error>,
) -> Result<Value, Error> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(output.count())
        .map_err(|_| Error::Capacity)?;
    for i in 0..output.count() {
        values.push(at(i)?);
    }
    Ok(View {
        data: values.into(),
        layout: output,
    }
    .record(true))
}

fn classify(a: &View, op: ElementOp) -> Result<Value, Error> {
    let mut out = Vec::new();
    out.try_reserve_exact(a.layout.count())
        .map_err(|_| Error::Capacity)?;
    for i in 0..a.layout.count() {
        let flag = match a.item(i) {
            Value::Float(x) if op == ElementOp::IsNan => x.is_nan(),
            Value::Float(x) => x.is_finite(),
            _ => op == ElementOp::IsFinite,
        };
        out.push(Value::Bool(flag));
    }
    Ok(Value::List(out))
}

fn unary(a: &View, op: ElementOp, args: &[Value]) -> Result<Value, Error> {
    let dtype = a.layout.dtype();
    if matches!(op, ElementOp::IsNan | ElementOp::IsFinite) {
        return classify(a, op);
    }
    let shape = a.layout.shape();
    if op == ElementOp::Clip {
        width::validate(&args[1..], dtype)?;
        clip(&args[1], &args[1], &args[2])?;
        return collect(Layout::from_shape(dtype, shape)?, |i| {
            clip(a.item(i), &args[1], &args[2])
        });
    }
    if op == ElementOp::Abs {
        return collect(Layout::from_shape(dtype, shape)?, |i| {
            compute(op, a.item(i), a.item(i), dtype)
        });
    }
    let kind = if dtype == DType::F32 {
        dtype
    } else {
        DType::F64
    };
    collect(Layout::from_shape(kind, shape)?, |i| {
        op.float(exact(a.item(i))?, 0.0, kind == DType::F32)
            .map(Value::Float)
    })
}

fn joined(a: &View, b: &View, axis: usize, stack: bool) -> Result<Layout, Error> {
    if a.layout.dtype() != b.layout.dtype() {
        return Err(Error::Range);
    }
    let mut dims = a.layout.shape().to_vec();
    let other = b.layout.shape();
    if dims.len() != other.len() || axis > dims.len() {
        return Err(Error::Shape);
    }
    if stack {
        if dims != other || dims.len() == MAX_RANK {
            return Err(Error::Shape);
        }
        dims.insert(axis, 2);
    } else {
        if axis == dims.len() {
            return Err(Error::Shape);
        }
        let total = dims[axis].checked_add(other[axis]).ok_or(Error::Overflow)?;
        dims[axis] = other[axis];
        if dims != other {
            return Err(Error::Shape);
        }
        dims[axis] = total;
    }
    Layout::from_shape(a.layout.dtype(), &dims)
}

fn concatenate(a: &View, b: &View, out: Layout, axis: usize, stack: bool) -> Result<Value, Error> {
    let block =
        usize::try_from(out.strides()[axis] / out.dtype().bytes()).map_err(|_| Error::Overflow)?;
    let period = block
        .checked_mul(out.shape()[axis])
        .ok_or(Error::Overflow)?;
    let split = if stack {
        block
    } else {
        block * a.layout.shape()[axis]
    };
    let (mut i, mut j) = (0, 0);
    collect(out, |pos| {
        if pos % period < split {
            i += 1;
            Ok(a.item(i - 1).clone())
        } else {
            j += 1;
            Ok(b.item(j - 1).clone())
        }
    })
}

pub(super) fn build(
    op: ElementOp,
    args: &[Value],
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    if op.binary() {
        let pair = Pair::plan(op, args).map_err(fail)?;
        charge(pair.output.count())?;
        return collect(pair.output.clone(), |i| pair.at(op, i)).map_err(fail);
    }
    let a = View::read(&args[0]).map_err(fail)?;
    if matches!(op, ElementOp::Stack | ElementOp::Concatenate) {
        let b = View::read(&args[1]).map_err(fail)?;
        let axis = index(&args[2]).map_err(fail)?;
        let stack = op == ElementOp::Stack;
        let output = joined(&a, &b, axis, stack).map_err(fail)?;
        charge(output.count())?;
        return concatenate(&a, &b, output, axis, stack).map_err(fail);
    }
    charge(a.layout.count())?;
    unary(&a, op, args).map_err(fail)
}

pub(super) fn quantize(
    args: &[Value],
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    let [values, Value::Float(low), Value::Float(high)] = args else {
        return Err(fail(Error::Element));
    };
    let width = high - low;
    if width <= 0.0 || !width.is_finite() {
        return Err(fail(Error::Quantization));
    }
    let scale = 254.0 / width;
    if !scale.is_finite() {
        return Err(fail(Error::Quantization));
    }
    let data = list(values).map_err(fail)?;
    charge(data.len())?;
    let mut codes = Vec::new();
    codes
        .try_reserve_exact(data.len())
        .map_err(|_| fail(Error::Capacity))?;
    for item in data {
        let Value::Float(value) = item else {
            return Err(fail(Error::Element));
        };
        let code = if value >= high {
            127
        } else if value > low {
            // The input is inside the finite interval. Truncation implements half-up rounding.
            #[allow(clippy::cast_possible_truncation)]
            let rounded = ((value - low) * scale + 0.5) as i64;
            (rounded - 127).clamp(-127, 127)
        } else {
            -127
        };
        codes.push(Value::Int(code));
    }
    Ok(Value::List(codes))
}
