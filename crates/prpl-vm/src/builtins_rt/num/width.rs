//! Check representability before allocating narrow owners or mutating a copy.
use super::{Control, DType, Error, Layout, Value, View, axes, fault};
use prpl_constants::types;

pub(super) fn dtype(value: &Value) -> Result<DType, Error> {
    let (Value::Text(kind) | Value::JsonText(kind)) = value else {
        return Err(Error::Element);
    };
    match kind.as_str() {
        types::I8 => Ok(DType::I8),
        types::U8 => Ok(DType::U8),
        types::I16 => Ok(DType::I16),
        types::U16 => Ok(DType::U16),
        types::I32 => Ok(DType::I32),
        types::U32 => Ok(DType::U32),
        types::I64 => Ok(DType::I64),
        types::F32 => Ok(DType::F32),
        types::F64 => Ok(DType::F64),
        _ => Err(Error::Element),
    }
}

pub(super) fn name(kind: DType) -> &'static str {
    match kind {
        DType::I8 => types::I8,
        DType::U8 => types::U8,
        DType::I16 => types::I16,
        DType::U16 => types::U16,
        DType::I32 => types::I32,
        DType::U32 => types::U32,
        DType::I64 => types::I64,
        DType::F32 => types::F32,
        DType::F64 => types::F64,
        _ => unreachable!("no hosted storage for this dtype"),
    }
}

fn representable(value: &Value, kind: DType) -> bool {
    match (value, kind) {
        (Value::Int(n), DType::I8) => i8::try_from(*n).is_ok(),
        (Value::Int(n), DType::U8) => u8::try_from(*n).is_ok(),
        (Value::Int(n), DType::I16) => i16::try_from(*n).is_ok(),
        (Value::Int(n), DType::U16) => u16::try_from(*n).is_ok(),
        (Value::Int(n), DType::I32) => i32::try_from(*n).is_ok(),
        (Value::Int(n), DType::U32) => u32::try_from(*n).is_ok(),
        (Value::Int(_), DType::I64) | (Value::Float(_), DType::F64) => true,
        (Value::Float(n), DType::F32) => {
            // A successful round trip is the condition for allowing this cast.
            #[allow(clippy::cast_possible_truncation)]
            let round_trip = f64::from(*n as f32);
            !n.is_nan() && round_trip.to_bits() == n.to_bits()
        }
        _ => false,
    }
}

// A domain error in a binary32 kernel can produce a stored NaN. Conversions
// into binary32 still reject an arbitrary binary64 NaN before narrowing.
pub(super) fn validate_owner(values: &[Value], kind: DType) -> Result<(), Error> {
    for v in values {
        if kind == DType::F32 && matches!(v,Value::Float(n) if n.is_nan()) {
            continue;
        }
        if !representable(v, kind) {
            return Err(Error::Range);
        }
    }
    Ok(())
}

pub(super) fn validate(values: &[Value], kind: DType) -> Result<(), Error> {
    for v in values {
        if !representable(v, kind) {
            return Err(Error::Range);
        }
    }
    Ok(())
}

fn fill_scalar(kind: DType, one: bool) -> Value {
    if matches!(kind, DType::F32 | DType::F64) {
        Value::Float(f64::from(u8::from(one)))
    } else {
        Value::Int(i64::from(one))
    }
}

fn plan_fill(func: &str, args: &[Value]) -> Result<(Layout, Value), Error> {
    if func == "zeros_like" {
        let view = View::read(&args[0])?;
        let a = &view.layout;
        return Ok((
            Layout::dense(a.dtype(), a.count(), a.shape())?,
            fill_scalar(a.dtype(), false),
        ));
    }
    let kind = dtype(args.last().ok_or(Error::Shape)?)?;
    let value = if func == "full" {
        args[1].clone()
    } else {
        fill_scalar(kind, true)
    };
    validate(std::slice::from_ref(&value), kind)?;
    let shape = axes::<usize>(&args[0])?;
    let count = if shape.contains(&0) {
        0
    } else {
        shape
            .iter()
            .try_fold(1_usize, |n, &k| n.checked_mul(k))
            .ok_or(Error::Overflow)?
    };
    Ok((Layout::dense(kind, count, &shape)?, value))
}

fn plan_cast(args: &[Value]) -> Result<(Layout, View), Error> {
    let source = View::read(&args[0])?;
    let kind = dtype(&args[1])?;
    let a = &source.layout;
    if matches!(kind, DType::F32 | DType::F64) != matches!(a.dtype(), DType::F32 | DType::F64) {
        return Err(Error::Range);
    }
    let layout = Layout::dense(kind, a.count(), a.shape())?;
    for i in 0..a.count() {
        let pos = a.flat_index(i).ok_or(Error::Bounds)?;
        if !representable(&source.data[pos], kind) {
            return Err(Error::Range);
        }
    }
    Ok((layout, source))
}

pub(super) fn build(
    func: &str,
    args: &[Value],
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    if func == "astype" {
        let (layout, source) = plan_cast(args).map_err(fail)?;
        charge(layout.count())?;
        let data = source.materialize().map_err(fail)?.into();
        return Ok(View { data, layout }.record(true));
    }
    let (layout, value) = plan_fill(func, args).map_err(fail)?;
    charge(layout.count())?;
    Ok(super::generate::filled(layout, &value)
        .map_err(fail)?
        .record(true))
}
