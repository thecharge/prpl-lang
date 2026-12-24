//! Rolling reductions carry only the trailing input cells into the next call.
use super::{
    Checked, Column, Frame, SCHEMA, V, assemble, bitmap, checked_frame, concat, group, make_column,
    number, record, text,
};

fn projected<'a>(src: &'a V, name: &str) -> Checked<Frame<'a>> {
    let mut frame = checked_frame(src)?;
    frame.cols = vec![frame.column(name)?];
    Ok(frame)
}

fn window(col: Column<'_>, start: usize, width: usize, required: usize, op: &str) -> Checked<V> {
    let dtype = group::dtype(op, col)?;
    let mut output = Vec::with_capacity(col.data.len() - start);
    let mut flags = Vec::with_capacity(output.capacity());
    let mut samples = Vec::new();
    let mut valid = 0;
    for i in 0..col.data.len() {
        valid += usize::from(col.valid(i));
        if i >= width {
            valid -= usize::from(col.valid(i - width));
        }
        if i < start {
            continue;
        }
        let (value, present) = if valid < required {
            (concat::placeholder(dtype), false)
        } else if op == "count" {
            (V::Int(i64::try_from(valid).map_err(|_| SCHEMA)?), true)
        } else {
            group::reduce_into(
                col,
                (i + 1).saturating_sub(width)..i + 1,
                op,
                dtype,
                &mut samples,
            )?
        };
        output.push(value);
        flags.push(present);
    }
    Ok(make_column(
        col.name,
        dtype,
        V::List(output),
        bitmap(flags.into_iter()),
    ))
}

pub(super) fn run(args: &[V]) -> Checked<V> {
    let name = text(&args[1])?;
    let input = projected(&args[0], name)?;
    let tail = projected(&args[5], name)?;
    let (width, required) = bounds(args, tail.labels.len())?;
    let combined = concat::concat(&tail, &input)?;
    let all = checked_frame(&combined)?;
    let column = window(
        all.cols[0],
        tail.labels.len(),
        width,
        required,
        text(&args[4])?,
    )?;
    let result = assemble(V::List(input.labels.to_vec()), vec![column])?;
    let start = all.labels.len().saturating_sub(width - 1);
    let rows = (start..all.labels.len()).collect::<Vec<_>>();
    let carry = all.gather_ordered(&all.cols, &rows)?;
    Ok(record([("result", result), ("carry", carry)]))
}

fn bounds(args: &[V], prior: usize) -> Checked<(usize, usize)> {
    let width = usize::try_from(number(&args[2])?).map_err(|_| SCHEMA)?;
    let required = usize::try_from(number(&args[3])?).map_err(|_| SCHEMA)?;
    if required == 0 || required > width || prior >= width {
        return Err(SCHEMA);
    }
    Ok((width, required))
}
