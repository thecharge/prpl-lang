//! Validate all numeric NPY metadata before requesting a payload allocation.
use super::{Control, DType, Error, Value, View, fault, list};
use prpl_stdlib::array::Npy;

fn byte(value: &Value) -> Result<u8, Error> {
    match value {
        Value::Int(i) => u8::try_from(*i).map_err(|_| Error::Npy),
        _ => Err(Error::Npy),
    }
}

fn bytes(item: &Value, kind: DType) -> [u8; 8] {
    match item {
        Value::Int(i) => i.to_le_bytes(),
        Value::Float(x) if kind == DType::F32 => {
            // The input owner already passed binary32 validation.
            #[allow(clippy::cast_possible_truncation)]
            let repr = (*x as f32).to_bits();
            u64::from(repr).to_le_bytes()
        }
        Value::Float(x) => x.to_le_bytes(),
        _ => unreachable!("numeric owner"),
    }
}

fn scalar(data: &[Value], kind: DType, big: bool) -> Result<Value, Error> {
    let mut buffer = [0; 8];
    let cell = &mut buffer[..data.len()];
    for (out, v) in cell.iter_mut().zip(data) {
        *out = byte(v)?;
    }
    if big {
        cell.reverse();
    }
    if kind == DType::F32 {
        let repr = cell.try_into().map_err(|_| Error::Npy)?;
        return Ok(Value::Float(f64::from(f32::from_le_bytes(repr))));
    }
    if kind == DType::F64 {
        return Ok(Value::Float(f64::from_le_bytes(buffer)));
    }
    if matches!(kind, DType::I8 | DType::I16 | DType::I32) && buffer[data.len() - 1] >= 128 {
        buffer[data.len()..].fill(255);
    }
    Ok(Value::Int(i64::from_le_bytes(buffer)))
}

fn plan(data: &[Value]) -> Result<(Npy, &[Value]), Error> {
    let prefix = data
        .get(..10)
        .ok_or(Error::Npy)?
        .iter()
        .map(byte)
        .collect::<Result<Vec<_>, _>>()?;
    let end = 10 + Npy::prefix(&prefix)?;
    let header = data
        .get(10..end)
        .ok_or(Error::Npy)?
        .iter()
        .map(byte)
        .collect::<Result<Vec<_>, _>>()?;
    let payload = &data[end..];
    let info = Npy::parse(&header, payload.len())?;
    Ok((info, payload))
}

fn decode(
    data: &[Value],
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    let (info, payload) = plan(data).map_err(fail)?;
    let count = info.layout.count();
    let dtype = info.layout.dtype();
    let width = usize::try_from(dtype.bytes()).map_err(|_| fail(Error::Npy))?;
    charge(count)?;
    let mut values = Vec::new();
    values
        .try_reserve_exact(count)
        .map_err(|_| fail(Error::Capacity))?;
    for cell in payload.chunks_exact(width) {
        values.push(scalar(cell, dtype, info.big_endian).map_err(fail)?);
    }
    Ok(View {
        data: values.into(),
        layout: info.layout,
    }
    .record(true))
}

pub(super) fn build(
    name: &str,
    value: &Value,
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    if name == "load" {
        return decode(list(value).map_err(fail)?, line, charge);
    }
    let source = View::read(value).map_err(fail)?;
    let header = Npy::header(&source.layout).map_err(fail)?;
    let dtype = source.layout.dtype();
    let width = usize::try_from(dtype.bytes()).map_err(|_| fail(Error::Npy))?;
    let count = source.layout.count();
    let len = count
        .checked_mul(width)
        .and_then(|n| n.checked_add(header.len()))
        .ok_or_else(|| fail(Error::Capacity))?;
    charge(len)?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(len)
        .map_err(|_| fail(Error::Capacity))?;
    let scalar = |b| Value::Int(i64::from(b));
    output.extend(header.into_iter().map(scalar));
    for i in 0..count {
        output.extend(
            bytes(source.item(i), dtype)
                .into_iter()
                .take(width)
                .map(scalar),
        );
    }
    Ok(Value::List(output))
}
