//! CSV interchange keeps null positions separate from typed placeholders.
use super::{
    Checked, V, assemble, bitmap, checked_frame, concat, fits, list, make_column, text, validate,
};
use prpl_diag::native::{FRAME_CSV as CSV, FRAME_MARKER as MARKER};
use std::collections::BTreeSet;

fn marker(v: &V) -> Checked<&str> {
    let s = text(v)?;
    if s.is_empty() || s.contains([',', '"', '\n', '\r', '\0']) {
        return Err(MARKER);
    }
    Ok(s)
}
pub(super) fn parse(s: &str, dtype: &str) -> Checked<V> {
    let cell = match dtype {
        "i32" | "i64" => V::Int(s.parse().map_err(|_| CSV)?),
        "bool" => V::Bool(s.parse().map_err(|_| CSV)?),
        "text" => V::Text(s.to_owned()),
        "f64" => {
            let value: f64 = s.parse().map_err(|_| CSV)?;
            if !value.is_finite() {
                return Err(CSV);
            }
            V::Float(value)
        }
        _ => return Err(CSV),
    };
    if !fits(&cell, dtype) {
        return Err(CSV);
    }
    Ok(cell)
}

struct Builder<'a> {
    name: String,
    dtype: &'a str,
    values: Vec<V>,
    valid: Vec<bool>,
}
impl<'a> Builder<'a> {
    fn new(name: &str, dtype: &'a V) -> Checked<Self> {
        let dtype = text(dtype)?;
        validate(dtype, &[])?;
        Ok(Self {
            name: name.to_owned(),
            dtype,
            values: Vec::new(),
            valid: Vec::new(),
        })
    }
    fn push(&mut self, s: &str, null: &str) -> Checked<()> {
        let present = s != null;
        let v = if present {
            parse(s, self.dtype)?
        } else {
            concat::placeholder(self.dtype)
        };
        self.values.push(v);
        self.valid.push(present);
        Ok(())
    }
    fn finish(self) -> V {
        make_column(
            &self.name,
            self.dtype,
            V::List(self.values),
            bitmap(self.valid.into_iter()),
        )
    }
}

fn header<'a, 'b>(
    names: impl Iterator<Item = &'b str>,
    types: &'a [V],
) -> Checked<Vec<Builder<'a>>> {
    let mut seen = BTreeSet::new();
    names
        .zip(types)
        .map(|(name, dtype)| {
            if name.is_empty() || !seen.insert(name) {
                return Err(CSV);
            }
            Builder::new(name, dtype)
        })
        .collect()
}

pub(super) fn read(args: &[V]) -> Checked<V> {
    let chunks = list(&args[0])?
        .iter()
        .map(text)
        .collect::<Checked<Vec<_>>>()?;
    let types = list(&args[1])?;
    let null = marker(&args[2])?;
    let mut columns: Vec<Builder<'_>> = Vec::new();
    let mut labels = Vec::new();
    prpl_stdlib::data::csv_rows(chunks, |row| {
        if row.is_empty() || row.len() != types.len() {
            return Err(CSV);
        }
        if columns.is_empty() {
            columns = header(row.iter(), types)?;
        } else {
            for (col, s) in columns.iter_mut().zip(row) {
                col.push(s, null)?;
            }
            labels.push(V::Int(i64::try_from(labels.len()).map_err(|_| CSV)?));
        }
        Ok(())
    })?;
    if columns.is_empty() {
        return Err(CSV);
    }
    assemble(
        V::List(labels),
        columns.into_iter().map(Builder::finish).collect(),
    )
}

fn quote(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
}
fn write_cell(out: &mut String, v: &V, null: &str) -> Checked<()> {
    if matches!(v,V::Float(x) if !x.is_finite()) {
        return Err(CSV);
    }
    let s = crate::value::show_value(v);
    if s == null {
        return Err(MARKER);
    }
    if matches!(v, V::Text(_) | V::JsonText(_)) {
        quote(out, &s);
    } else {
        out.push_str(&s);
    }
    Ok(())
}
pub(super) fn write(args: &[V]) -> Checked<V> {
    let t = checked_frame(&args[0])?;
    let null = marker(&args[1])?;
    let mut out = String::new();
    if t.cols.is_empty() {
        return Err(CSV);
    }
    for (j, col) in t.cols.iter().enumerate() {
        if col.name.is_empty() {
            return Err(CSV);
        }
        if j > 0 {
            out.push(',');
        }
        quote(&mut out, col.name);
    }
    out.push('\n');
    for i in 0..t.labels.len() {
        for (j, col) in t.cols.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            if col.valid(i) {
                write_cell(&mut out, &col.data[i], null)?;
            } else {
                out.push_str(null);
            }
        }
        out.push('\n');
    }
    Ok(V::Text(out))
}
