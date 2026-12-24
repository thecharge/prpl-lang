//! Replace a single typed column without evaluating absent cells.
use super::{
    Column, Control, SCHEMA, V, Vm, VmFault, assemble, checked_frame, concat, csv, fits,
    make_column, text, validate,
};
use prpl_diag::{code, native};
use prpl_stdlib::checked_float_to_i64;

fn cast(v: &V, dtype: &str) -> Option<V> {
    if matches!(v,V::Float(f) if !f.is_finite()) {
        return None;
    }
    if fits(v, dtype) {
        return Some(v.clone());
    }
    match (v, dtype) {
        (V::Text(s) | V::JsonText(s), _) => csv::parse(s, dtype).ok(),
        (_, "text") => Some(V::Text(crate::value::show_value(v))),
        (V::Int(n), "bool") => Some(V::Bool(*n != 0)),
        (V::Float(f), "bool") => Some(V::Bool(*f != 0.0)),
        (V::Bool(b), "i32" | "i64") => Some(V::Int(i64::from(*b))),
        (V::Bool(b), "f64") => Some(V::Float(f64::from(u8::from(*b)))),
        (V::Int(_), "f64") => Some(V::Float(crate::eval::as_f64(Some(v)))),
        (V::Float(f), "i32" | "i64") => checked_float_to_i64(*f).ok().map(V::Int),
        _ => None,
    }
}

fn transform(
    vm: &mut Vm<'_>,
    src: Column<'_>,
    dtype: &str,
    callback: Option<&V>,
    line: usize,
) -> Result<V, Control> {
    let mut out = Vec::with_capacity(src.data.len());
    for (i, v) in src.data.iter().enumerate() {
        if !src.valid(i) {
            out.push(concat::placeholder(dtype));
            continue;
        }
        let result = if let Some(f) = callback {
            Some(vm.invoke_value(f.clone(), vec![v.clone()], line)?)
        } else {
            cast(v, dtype)
        };
        let Some(cell) = result.filter(|v| fits(v, dtype)) else {
            let msg = format!(
                "{} '{}' {} {}",
                native::FRAME_CAST,
                src.name,
                native::FRAME_ROW,
                i + 1
            );
            return Err(Control::Fault(VmFault::new(code::F009, line, msg)));
        };
        out.push(cell);
    }
    Ok(make_column(
        src.name,
        dtype,
        V::List(out),
        src.bits.to_vec(),
    ))
}

pub(super) fn call(vm: &mut Vm<'_>, args: &[V], line: usize) -> Result<V, Control> {
    let fail = |msg| Control::Fault(VmFault::new(code::F009, line, msg));
    let frame = checked_frame(&args[0]).map_err(fail)?;
    let name = text(&args[1]).map_err(fail)?;
    let src = frame.column(name).map_err(fail)?;
    let callback = args.get(4);
    let dtype = text(&args[2 + usize::from(callback.is_some())]).map_err(fail)?;
    validate(dtype, &[]).map_err(fail)?;
    if callback.is_some() && text(&args[2]).map_err(fail)? != src.dtype {
        return Err(fail(SCHEMA));
    }
    let mut columns = Vec::with_capacity(frame.cols.len());
    for col in frame.cols {
        if col.name == name {
            columns.push(transform(vm, src, dtype, callback, line)?);
        } else {
            columns.push(make_column(
                col.name,
                col.dtype,
                V::List(col.data.to_vec()),
                col.bits.to_vec(),
            ));
        }
    }
    assemble(V::List(frame.labels.to_vec()), columns).map_err(fail)
}
