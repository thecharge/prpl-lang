//! Hosted numeric descriptors. Shared input lists preserve the owner across views.
use super::{Control, Value, Vm, VmFault};
use prpl_diag::{code, native};
use prpl_stdlib::array::{ArrayError as Error, DType, Layout, MAX_RANK, Transfer, arity};
use std::sync::Arc;
use width::{dtype, validate};

mod arithmetic;
mod generate;
mod npy;
mod order;
mod product;
mod reduce;
mod width;

struct View {
    data: Arc<[Value]>,
    layout: Layout,
}

fn fault(e: Error, line: usize) -> Control {
    let (code, message) = match e {
        Error::Zero => (code::F004, native::DIVISION_BY_ZERO),
        Error::Quantization => (code::F009, native::ARRAY_QUANTIZATION),
        Error::Npy => (code::F009, native::ARRAY_NPY),
        Error::Probability => (code::F009, native::ARRAY_PROBABILITY),
        Error::Empty => (code::F009, native::ARRAY_EMPTY),
        Error::Correction => (code::F009, native::ARRAY_CORRECTION),
        Error::Arithmetic => (code::F002, native::WHOLE_NUMBER_OVERFLOW),
        Error::Exponent => (code::F002, native::NEGATIVE_INTEGER_EXPONENT),
        Error::Range => (code::F009, native::ARRAY_RANGE),
        Error::Element => (code::F009, native::ARRAY_ELEMENTS),
        Error::Parameters => (code::F009, native::ARRAY_PARAMETERS),
        Error::Shape => (code::F009, native::SHAPE_MISMATCH),
        Error::Overlap => (code::F009, native::ARRAY_OVERLAP),
        Error::Capacity => (code::F008, native::ALLOCATION_SIZE_OVERFLOW),
        _ => (code::F009, native::ARRAY_BOUNDS),
    };
    Control::Fault(VmFault::new(code, line, message))
}

fn int(v: &Value) -> Result<i64, Error> {
    if let Value::Int(n) = v {
        Ok(*n)
    } else {
        Err(Error::Shape)
    }
}

fn index(v: &Value) -> Result<usize, Error> {
    usize::try_from(int(v)?).map_err(|_| Error::Bounds)
}

fn list(v: &Value) -> Result<&[Value], Error> {
    match v {
        Value::List(items) => Ok(items),
        Value::InputList(items) => Ok(items),
        _ => Err(Error::Shape),
    }
}

fn axes<T: TryFrom<i64>>(v: &Value) -> Result<Vec<T>, Error> {
    let values = list(v)?;
    if values.len() > MAX_RANK {
        return Err(Error::Shape);
    }
    values
        .iter()
        .map(|n| T::try_from(int(n)?).map_err(|_| Error::Bounds))
        .collect()
}

fn dimensions(items: &[Value]) -> Result<Vec<usize>, Error> {
    if let Some(first) = items.first()
        && let Ok(row) = list(first)
    {
        for other in items {
            if list(other)?.len() != row.len() {
                return Err(Error::Shape);
            }
        }
        Ok(vec![items.len(), row.len()])
    } else {
        Ok(vec![items.len()])
    }
}

impl View {
    fn copy(input: &Value, shape: &[usize]) -> Result<Self, Error> {
        let items = list(input)?;
        let mut data = Vec::new();
        if shape.len() == 2 {
            for row in items {
                data.extend_from_slice(list(row)?);
            }
        } else {
            data.extend_from_slice(items);
        }
        let dtype = if matches!(data.first(), Some(Value::Float(_))) {
            DType::F64
        } else {
            DType::I64
        };
        validate(&data, dtype)?;
        let layout = Layout::dense(dtype, data.len(), shape)?;
        Ok(Self {
            data: data.into(),
            layout,
        })
    }

    fn read(value: &Value) -> Result<Self, Error> {
        let Value::Record(rec) = value else {
            return Err(Error::Shape);
        };
        let field = |key: &str| rec.get(key).ok_or(Error::Shape);
        let dtype = dtype(field("dtype")?)?;
        let data = match field("data")? {
            Value::InputList(v) => v.clone(),
            Value::List(v) => Arc::from(v.as_slice()),
            _ => return Err(Error::Shape),
        };
        width::validate_owner(&data, dtype)?;
        let layout = Layout::checked(
            dtype,
            data.len(),
            int(field("offset")?)?,
            &axes(field("shape")?)?,
            &axes(field("strides")?)?,
        )?;
        Ok(Self { data, layout })
    }

    fn descriptor(&self, args: &[Value]) -> Result<Layout, Error> {
        Layout::checked(
            self.layout.dtype(),
            self.data.len(),
            int(&args[1])?,
            &axes(&args[2])?,
            &axes(&args[3])?,
        )
    }

    fn slice(&self, args: &[Value]) -> Result<Layout, Error> {
        self.layout.slice(
            index(&args[1])?,
            int(&args[2])?,
            int(&args[3])?,
            int(&args[4])?,
        )
    }

    fn selection(
        mut self,
        func: &str,
        args: &[Value],
        line: usize,
        mut charge: impl FnMut(usize) -> Result<(), Control>,
    ) -> Result<Value, Control> {
        let fail = |e| fault(e, line);
        match func {
            "reshape" | "ravel" => {
                let shape = if func == "ravel" {
                    vec![-1]
                } else {
                    axes(&args[1]).map_err(fail)?
                };
                let (layout, transfer) = self.layout.reshape(&shape).map_err(fail)?;
                if transfer == Transfer::Copied {
                    charge(layout.count())?;
                    self.data = self.materialize().map_err(fail)?.into();
                }
                self.layout = layout;
                Ok(self.record(transfer == Transfer::Copied))
            }
            _ => {
                let input = list(&args[1]).map_err(fail)?;
                let mask = func == "mask";
                let n = self.selection_len(mask, input).map_err(fail)?;
                charge(n)?;
                Ok(self.select(mask, input, n).map_err(fail)?.record(true))
            }
        }
    }

    fn transform(&mut self, func: &str, args: &[Value]) -> Result<(), Error> {
        self.layout = match func {
            "view" => self.descriptor(args)?,
            "slice" => self.slice(args)?,
            "transpose" if self.layout.shape().len() == 2 => self.layout.transpose(0, 1)?,
            "reverse" => self.layout.reverse(index(&args[1])?)?,
            "broadcast_to" => self.layout.broadcast_to(&axes(&args[1])?)?,
            "asarray" => return Ok(()),
            _ => return Err(Error::Shape),
        };
        Ok(())
    }

    fn record(self, copied: bool) -> Value {
        let kind = width::name(self.layout.dtype());
        let shape = self
            .layout
            .shape()
            .iter()
            .map(|&n| Value::Int(i64::try_from(n).expect("checked extent")))
            .collect();
        let strides = self
            .layout
            .strides()
            .iter()
            .copied()
            .map(Value::Int)
            .collect();
        Value::Record(
            [
                ("data".to_owned(), Value::InputList(self.data)),
                ("dtype".to_owned(), Value::Text(kind.to_owned())),
                ("shape".to_owned(), Value::List(shape)),
                ("strides".to_owned(), Value::List(strides)),
                ("offset".to_owned(), Value::Int(self.layout.offset())),
                (
                    "transfer".to_owned(),
                    Value::Text(if copied { "copied" } else { "shared" }.to_owned()),
                ),
            ]
            .into_iter()
            .collect(),
        )
    }

    fn materialize(&self) -> Result<Vec<Value>, Error> {
        let mut out = Vec::new();
        out.try_reserve_exact(self.layout.count())
            .map_err(|_| Error::Capacity)?;
        for i in 0..self.layout.count() {
            let slot = self.layout.flat_index(i).ok_or(Error::Bounds)?;
            out.push(self.data[slot].clone());
        }
        Ok(out)
    }

    fn selection_len(&self, mask: bool, input: &[Value]) -> Result<usize, Error> {
        if !mask {
            for index in input {
                self.layout.take_index(int(index)?)?;
            }
            return Ok(input.len());
        }
        if input.len() != self.layout.count() {
            return Err(Error::Shape);
        }
        input.iter().try_fold(0, |n, flag| match flag {
            Value::Bool(v) => Ok(n + usize::from(*v)),
            _ => Err(Error::Element),
        })
    }

    fn select(&self, mask: bool, input: &[Value], count: usize) -> Result<Self, Error> {
        let mut out = Vec::new();
        out.try_reserve_exact(count).map_err(|_| Error::Capacity)?;
        for (i, selector) in input.iter().enumerate() {
            let slot = if mask {
                if selector == &Value::Bool(false) {
                    continue;
                }
                self.layout.flat_index(i).ok_or(Error::Bounds)?
            } else {
                self.layout.take_index(int(selector)?)?
            };
            out.push(self.data[slot].clone());
        }
        Ok(Self {
            data: out.into(),
            layout: Layout::dense(self.layout.dtype(), count, &[count])?,
        })
    }

    fn assign(mut self, values: &[Value]) -> Result<Value, Error> {
        self.layout.unique()?;
        if values.len() != self.layout.count() {
            return Err(Error::Shape);
        }
        validate(values, self.layout.dtype())?;
        let mut output = self.data.to_vec();
        for (i, v) in values.iter().enumerate() {
            let slot = self.layout.flat_index(i).ok_or(Error::Bounds)?;
            output[slot] = v.clone();
        }
        self.data = output.into();
        Ok(self.record(true))
    }
}

fn sample(vm: &mut Vm<'_>, func: &str, args: &[Value], line: usize) -> Result<Value, Control> {
    use prpl_stdlib::array::Stream;
    let bad = || Control::Fault(VmFault::new(code::F009, line, native::ARRAY_WINDOW));
    if let [Value::Int(seed)] = args {
        return Ok(Value::Record(
            [("seed".to_owned(), Value::Int(*seed))]
                .into_iter()
                .collect(),
        ));
    }
    let [Value::Record(state), Value::Int(start), Value::Int(count)] = args else {
        return Err(bad());
    };
    let Some(Value::Int(seed)) = state.get("seed") else {
        return Err(bad());
    };
    let rng = Stream::new(*seed);
    let window = Stream::window(*start, *count).map_err(|_| bad())?;
    let capacity = || fault(Error::Capacity, line);
    let size = usize::try_from(*count).map_err(|_| capacity())?;
    let bytes = count.checked_mul(8).ok_or_else(capacity)?;
    vm.charge_alloc(bytes.cast_unsigned() + 16, line)?;
    let mut values = Vec::new();
    values.try_reserve_exact(size).map_err(|_| capacity())?;
    for i in window {
        values.push(match func {
            "words" => Value::Int(i64::from(rng.word(i))),
            "uniform" => Value::Float(rng.uniform(i)),
            _ => Value::Float(rng.normal(i)),
        });
    }
    Ok(Value::List(values))
}

fn make_array(
    value: &Value,
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    let shape = dimensions(list(value).map_err(fail)?).map_err(fail)?;
    let count = shape
        .iter()
        .try_fold(1_usize, |n, &extent| n.checked_mul(extent))
        .ok_or_else(|| fail(Error::Overflow))?;
    charge(count)?;
    View::copy(value, &shape)
        .map(|v| v.record(true))
        .map_err(fail)
}

pub(super) fn call(
    vm: &mut Vm<'_>,
    func: &str,
    args: &[Value],
    line: usize,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    if arity(func) != Some(args.len()) {
        return Err(fail(Error::Shape));
    }
    if matches!(func, "default_rng" | "words" | "uniform" | "normal") {
        return sample(vm, func, args, line);
    }
    let charge = |n: usize| {
        let bytes = u64::try_from(n)
            .unwrap_or(u64::MAX)
            .saturating_mul(8)
            .saturating_add(16);
        vm.charge_alloc(bytes, line)
    };
    if func == "quantize_sq8" {
        return arithmetic::quantize(args, line, charge);
    }
    if matches!(func, "load" | "save") {
        return npy::build(func, &args[0], line, charge);
    }
    if matches!(func, "sort" | "argsort" | "quantile" | "unique") {
        return order::build(func, args, line, charge);
    }
    if matches!(func, "dot" | "matmul") {
        return product::build(func, args, line, charge);
    }
    if let Some(reduction) = prpl_stdlib::array::Reduction::from_method(func) {
        return reduce::build(reduction, args, line, charge);
    }
    if let Some(op) = prpl_stdlib::array::ElementOp::from_method(func) {
        return arithmetic::build(op, args, line, charge);
    }
    if matches!(func, "astype" | "ones" | "full" | "zeros_like") {
        return width::build(func, args, line, charge);
    }
    if func == "array" {
        return make_array(&args[0], line, charge);
    }
    if matches!(
        func,
        "arange" | "linspace" | "zeros" | "eye" | "diag" | "meshgrid"
    ) {
        return generate::build(func, args, line, charge);
    }
    apply_view(func, args, line, charge)
}

fn apply_view(
    func: &str,
    args: &[Value],
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    let mut view = View::read(&args[0]).map_err(fail)?;
    match func {
        "values" => {
            charge(view.layout.count())?;
            view.materialize().map(Value::List).map_err(fail)
        }
        "reshape" | "ravel" | "take" | "mask" => view.selection(func, args, line, charge),
        "assign" => {
            charge(view.data.len())?;
            view.assign(list(&args[1]).map_err(fail)?).map_err(fail)
        }
        _ => {
            view.transform(func, args).map_err(fail)?;
            Ok(view.record(false))
        }
    }
}

#[test]
fn views_retain_their_input_allocation_and_only_assign_detaches() {
    let input = Value::List(vec![Value::Int(2), Value::Int(3)]);
    let original = View::copy(&input, &[2]).unwrap().record(true);
    let data = View::read(&original).unwrap().data;
    let mut reversed = View::read(&original).unwrap();
    reversed
        .transform("reverse", &[original, Value::Int(0)])
        .unwrap();
    assert!(Arc::ptr_eq(&data, &reversed.data));
    let written = reversed.assign(&[Value::Int(5), Value::Int(7)]).unwrap();
    let out = View::read(&written).unwrap();
    assert!(!Arc::ptr_eq(&data, &out.data));
    assert_eq!(&*out.data, &[Value::Int(7), Value::Int(5)]);
    assert_eq!(&*data, &[Value::Int(2), Value::Int(3)]);
}
