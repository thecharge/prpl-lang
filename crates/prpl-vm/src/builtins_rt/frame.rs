//! Pure labeled frames. Validate structural inputs before reading any payload.
mod concat;
mod convert;
mod csv;
mod fixed;
mod group;
mod join;
mod order;
mod parquet;
mod profile;
pub(super) use profile::quartile;
mod reshape;
mod rolling;
use super::{Control, Value as V, Vm, VmFault};
use prpl_diag::{
    code,
    native::{FRAME_LABEL as LABEL, FRAME_MASK as MASK, FRAME_SCHEMA as SCHEMA},
};
use std::collections::{BTreeMap, BTreeSet};

type Checked<T> = Result<T, &'static str>;

fn record<const N: usize>(fields: [(&str, V); N]) -> V {
    V::Record(
        fields
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}
fn get<'a>(v: &'a V, name: &str) -> Checked<&'a V> {
    let V::Record(fields) = v else {
        return Err(SCHEMA);
    };
    fields.get(name).ok_or(SCHEMA)
}
fn list(v: &V) -> Checked<&[V]> {
    match v {
        V::List(l) => Ok(l),
        V::InputList(l) => Ok(l),
        _ => Err(SCHEMA),
    }
}
fn text(v: &V) -> Checked<&str> {
    if let V::Text(s) | V::JsonText(s) = v {
        Ok(s)
    } else {
        Err(SCHEMA)
    }
}
fn number(v: &V) -> Checked<i64> {
    if let V::Int(n) = v {
        Ok(*n)
    } else {
        Err(SCHEMA)
    }
}
fn kind(v: &V) -> Checked<&'static str> {
    match v {
        V::Int(_) => Ok("i64"),
        V::Float(_) => Ok("f64"),
        V::Text(_) | V::JsonText(_) => Ok("text"),
        V::Bool(_) => Ok("bool"),
        _ => Err(SCHEMA),
    }
}
fn index(v: &V) -> Checked<&[V]> {
    let labels = list(v)?;
    let dtype = labels.first().map(kind).transpose()?.unwrap_or("i64");
    if !matches!(dtype, "i64" | "text") || labels.iter().any(|x| kind(x) != Ok(dtype)) {
        return Err(SCHEMA);
    }
    Ok(labels)
}
fn names(v: &V) -> Checked<Vec<&str>> {
    let mut seen = BTreeSet::new();
    list(v)?
        .iter()
        .map(|x| {
            let name = text(x)?;
            if !seen.insert(name) {
                return Err(LABEL);
            }
            Ok(name)
        })
        .collect()
}
fn categorical(data: &V, categories: &V) -> Checked<V> {
    let lookup: BTreeMap<_, _> = names(categories)?.into_iter().zip(0i64..).collect();
    let codes = list(data)?
        .iter()
        .map(|v| lookup.get(text(v)?).copied().map(V::Int).ok_or(LABEL))
        .collect::<Checked<Vec<_>>>()?;
    Ok(record([
        ("categories", categories.clone()),
        ("codes", V::List(codes)),
    ]))
}

#[derive(Clone, Copy)]
struct Column<'a> {
    name: &'a str,
    dtype: &'a str,
    data: &'a [V],
    bits: &'a [V],
}

fn bitmap(flags: impl Iterator<Item = bool>) -> Vec<V> {
    let mut bytes = Vec::new();
    let mut byte = 0;
    for (i, flag) in flags.enumerate() {
        if i % 8 == 0 {
            bytes.push(V::Int(0));
            byte = 0;
        }
        byte |= i64::from(flag) << (i % 8);
        bytes[i / 8] = V::Int(byte);
    }
    bytes
}
fn fits(v: &V, dtype: &str) -> bool {
    if dtype == "i32" {
        return matches!(v,V::Int(i) if i32::try_from(*i).is_ok());
    }
    kind(v) == Ok(dtype)
}
fn validate(dtype: &str, data: &[V]) -> Checked<()> {
    if !matches!(dtype, "bool" | "i32" | "i64" | "f64" | "text")
        || data.iter().any(|v| !fits(v, dtype))
    {
        return Err(SCHEMA);
    }
    Ok(())
}
fn make_column(name: &str, dtype: &str, data: V, validity: Vec<V>) -> V {
    record([
        ("name", V::Text(name.into())),
        ("dtype", V::Text(dtype.into())),
        ("data", data),
        ("validity", V::List(validity)),
    ])
}
fn mask(flags: &V, len: usize) -> Checked<&[V]> {
    let flags = list(flags).map_err(|_| MASK)?;
    if flags.len() != len || flags.iter().any(|f| !matches!(f, V::Bool(_))) {
        return Err(MASK);
    }
    Ok(flags)
}
fn build(args: &[V]) -> Checked<V> {
    let dtype = text(&args[1])?;
    let data = list(&args[2])?;
    validate(dtype, data)?;
    let flags = mask(&args[3], data.len())?;
    let bits = bitmap(flags.iter().map(|x| matches!(x, V::Bool(true))));
    Ok(make_column(text(&args[0])?, dtype, args[2].clone(), bits))
}
impl<'a> Column<'a> {
    fn read(value: &'a V, n: usize) -> Checked<Self> {
        let name = text(get(value, "name")?)?;
        let dtype = text(get(value, "dtype")?)?;
        let data = list(get(value, "data")?)?;
        let bits = list(get(value, "validity")?)?;
        if data.len() != n || bits.len() != n.div_ceil(8) {
            return Err(SCHEMA);
        }
        validate(dtype, data)?;
        for (i, byte) in bits.iter().enumerate() {
            let limit = 1i64 << ((n - i * 8).min(8));
            if !(0..limit).contains(&number(byte)?) {
                return Err(SCHEMA);
            }
        }
        Ok(Self {
            name,
            dtype,
            data,
            bits,
        })
    }
    fn valid(self, i: usize) -> bool {
        matches!(self.bits[i/8],V::Int(byte) if byte&(1<<(i%8))!=0)
    }
    fn gather(self, rows: &[usize]) -> V {
        let data = V::List(rows.iter().map(|&i| self.data[i].clone()).collect());
        make_column(
            self.name,
            self.dtype,
            data,
            bitmap(rows.iter().map(|&i| self.valid(i))),
        )
    }
    fn replace(self, args: &[V]) -> Checked<V> {
        let fill = args.len() == 3;
        let new = &args[args.len() - 1];
        if !fits(new, self.dtype) || !fits(&args[2], self.dtype) {
            return Err(SCHEMA);
        }
        let data = self
            .data
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let change = if fill {
                    !self.valid(i)
                } else {
                    self.valid(i) && same_cell(v, &args[2])
                };
                if change { new.clone() } else { v.clone() }
            })
            .collect();
        let bits = bitmap((0..self.data.len()).map(|i| fill || self.valid(i)));
        Ok(make_column(self.name, self.dtype, V::List(data), bits))
    }
}
fn same_cell(a: &V, b: &V) -> bool {
    match (a, b) {
        (V::Float(x), V::Float(y)) => x.to_bits() == y.to_bits(),
        _ => a == b,
    }
}

fn assemble(labels: V, columns: Vec<V>) -> Checked<V> {
    let rows = list(&labels)?.len();
    let names = columns
        .iter()
        .map(|c| get(c, "name").cloned())
        .collect::<Checked<Vec<_>>>()?;
    Ok(record([
        ("index", labels),
        ("names", V::List(names)),
        ("columns", V::List(columns)),
        ("rows", V::Int(i64::try_from(rows).map_err(|_| SCHEMA)?)),
    ]))
}

struct Frame<'a> {
    labels: &'a [V],
    cols: Vec<Column<'a>>,
}
impl<'a> Frame<'a> {
    fn read(labels: &'a V, schema: &'a V, columns: &'a V) -> Checked<Self> {
        let labels = index(labels)?;
        let names = names(schema)?;
        let mut by_name = BTreeMap::new();
        for v in list(columns)? {
            let col = Column::read(v, labels.len())?;
            if by_name.insert(col.name, col).is_some() {
                return Err(LABEL);
            }
        }
        if names.len() != by_name.len() {
            return Err(SCHEMA);
        }
        let cols = names
            .iter()
            .map(|key| by_name.remove(key).ok_or(LABEL))
            .collect::<Checked<_>>()?;
        Ok(Self { labels, cols })
    }
    fn column(&self, key: &str) -> Checked<Column<'a>> {
        self.cols
            .iter()
            .find(|c| c.name == key)
            .copied()
            .ok_or(LABEL)
    }
    fn select(&self, keys: &V) -> Checked<Vec<Column<'a>>> {
        names(keys)?
            .into_iter()
            .map(|key| self.column(key))
            .collect()
    }
    fn rows(&self, op: &str, args: &[V]) -> Checked<Vec<usize>> {
        let n = self.labels.len();
        let pos = |v: &V| position(n, v);
        let range = match op {
            "head" => 0..pos(&args[1])?,
            "tail" => n - pos(&args[1])?..n,
            "iloc" => pos(&args[1])?..pos(&args[2])?,
            "loc" => bound(self.labels, &args[1])?.start..bound(self.labels, &args[2])?.end,
            "filter" => {
                let flags = mask(&args[1], n)?;
                return Ok((0..n)
                    .filter(|&i| matches!(flags[i], V::Bool(true)))
                    .collect());
            }
            "dropna" => {
                let cols = self.select(&args[1])?;
                return Ok((0..n)
                    .filter(|&i| cols.iter().all(|c| c.valid(i)))
                    .collect());
            }
            _ => 0..n,
        };
        Ok(range.collect())
    }

    fn edit(&mut self, op: &str, args: &'a [V]) -> Checked<()> {
        match op {
            "select" => self.cols = self.select(&args[1])?,
            "drop" => {
                let name = self.column(text(&args[1])?)?.name;
                self.cols.retain(|c| c.name != name);
            }
            "rename" => self.rename(args)?,
            "assign" => {
                let col = Column::read(&args[1], self.labels.len())?;
                if let Some(target) = self.cols.iter_mut().find(|c| c.name == col.name) {
                    *target = col;
                } else {
                    self.cols.push(col);
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn rename(&mut self, args: &'a [V]) -> Checked<()> {
        let old = self.column(text(&args[1])?)?.name;
        let new = text(&args[2])?;
        if old != new && self.column(new).is_ok() {
            return Err(LABEL);
        }
        for col in &mut self.cols {
            if col.name == old {
                col.name = new;
            }
        }

        Ok(())
    }
    fn values(&self, op: &str, key: &V) -> Checked<V> {
        let col = self.column(text(key)?)?;
        if op == "values" {
            return Ok(V::List(col.data.to_vec()));
        }
        Ok(V::List(
            (0..self.labels.len())
                .map(|i| V::Bool(!col.valid(i)))
                .collect(),
        ))
    }
    fn execute(mut self, op: &str, args: &'a [V]) -> Checked<V> {
        if matches!(op, "isna" | "values") {
            return self.values(op, &args[1]);
        }
        self.edit(op, args)?;
        let rows = self.rows(op, args)?;
        let target = if matches!(op, "replace" | "fillna") {
            Some(self.column(text(&args[1])?)?.name)
        } else {
            None
        };
        let mut columns = Vec::new();
        for col in &self.cols {
            columns.push(if Some(col.name) == target {
                col.replace(args)?
            } else {
                col.gather(&rows)
            });
        }
        let mut labels = V::List(rows.iter().map(|&i| self.labels[i].clone()).collect());
        if op == "reset_index" {
            let name = text(&args[1])?;
            if self.column(name).is_ok() {
                return Err(LABEL);
            }
            let dtype = self.labels.first().map(kind).transpose()?.unwrap_or("i64");
            columns.insert(
                0,
                make_column(name, dtype, labels, bitmap(rows.iter().map(|_| true))),
            );
            labels = V::List(
                (0..i64::try_from(rows.len()).map_err(|_| SCHEMA)?)
                    .map(V::Int)
                    .collect(),
            );
        }
        assemble(labels, columns)
    }
}
fn bound(labels: &[V], label: &V) -> Checked<std::ops::Range<usize>> {
    let start = labels.iter().position(|v| v == label).ok_or(LABEL)?;
    let end = start + labels[start..].iter().take_while(|v| *v == label).count();
    if labels[end..].contains(label) {
        return Err(LABEL);
    }
    Ok(start..end)
}

fn checked_frame(src: &V) -> Checked<Frame<'_>> {
    let f = Frame::read(get(src, "index")?, get(src, "names")?, get(src, "columns")?)?;
    if number(get(src, "rows")?)? != i64::try_from(f.labels.len()).map_err(|_| SCHEMA)? {
        return Err(SCHEMA);
    }
    Ok(f)
}
type NumericColumn<'a> = (&'a str, Vec<Option<f64>>);
/// Return numeric columns in the requested order for a scatter matrix.
pub(super) fn numeric_columns<'a>(src: &'a V, keys: &V) -> Checked<Vec<NumericColumn<'a>>> {
    let f = checked_frame(src)?;
    let selected = f.select(keys)?;
    let width = selected.len();
    if !(1..=8).contains(&width)
        || f.labels.len() > (1_048_576 - 5 * width * width) / (width * width)
    {
        return Err(SCHEMA);
    }
    let mut result = Vec::new();
    for col in selected {
        let mut values = Vec::with_capacity(f.labels.len());
        for (i, item) in col.data.iter().enumerate() {
            values.push(if col.valid(i) {
                Some(numeric_value(item)?)
            } else {
                None
            });
        }
        result.push((col.name, values));
    }
    Ok(result)
}
fn numeric_value(value: &V) -> Checked<f64> {
    match value {
        V::Float(x) if x.is_finite() => Ok(*x),
        V::Int(n) => prpl_stdlib::array::exact_float(*n).map_err(|_| SCHEMA),
        _ => Err(SCHEMA),
    }
}
fn run(op: &str, args: &[V]) -> Checked<V> {
    match op {
        "rolling" => rolling::run(args),
        "describe" => profile::describe(args),
        "read_csv" => csv::read(args),
        "to_csv" => csv::write(args),
        "Index" => index(&args[0]).map(|v| V::List(v.to_vec())),
        "Categorical" => categorical(&args[0], &args[1]),
        "column" => build(args),
        "new" => Frame::read(&args[0], &args[1], &args[2])?.execute(op, args),
        _ => transform(op, args),
    }
}
fn transform(op: &str, args: &[V]) -> Checked<V> {
    match op {
        "groupby" => group::groupby(args),
        "agg" | "sum" | "min" | "max" | "count" | "mean" => group::agg(op, args),
        "positions" => order::positions(&args[0], &args[1]),
        "concat" => concat::concat(&checked_frame(&args[0])?, &checked_frame(&args[1])?),
        "sort_values" | "unique" | "value_counts" | "drop_duplicates" => {
            checked_frame(&args[0])?.ordered(op, args)
        }
        _ => checked_frame(&args[0])?.execute(op, args),
    }
}

fn frame_error(line: usize, msg: &'static str) -> Control {
    let code = if msg == prpl_diag::native::WHOLE_NUMBER_OVERFLOW {
        code::F002
    } else {
        code::F009
    };
    Control::Fault(VmFault::new(code, line, msg))
}
pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let fault = |msg| frame_error(line, msg);
    if prpl_stdlib::frame::arity(op) != Some(args.len()) {
        return Err(fault(SCHEMA));
    }
    let bytes = args
        .iter()
        .map(crate::value::size_deep_value)
        .fold(64u64, u64::saturating_add);
    vm.charge_alloc(bytes, line)?;
    if op == "group_fixed" {
        return fixed::group(vm, args, line);
    }
    if matches!(op, "read_parquet" | "to_parquet") {
        return parquet::call(vm, op, args, line);
    }
    transform_table(vm, op, args, line)
}

fn transform_table(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let fault = |msg| frame_error(line, msg);
    if op == "resample" {
        let calendar = profile::Calendar::read(args).map_err(fault)?;
        vm.charge_alloc(calendar.bytes(), line)?;
        return calendar.result().map_err(fault);
    }
    if matches!(op, "pivot_table" | "melt") {
        let shape = reshape::Plan::read(op, args).map_err(fault)?;
        vm.charge_alloc(shape.bytes().map_err(fault)?, line)?;
        return shape.result().map_err(fault);
    }
    if matches!(op, "apply" | "astype") {
        return convert::call(vm, args, line);
    }
    if matches!(op, "join" | "merge") {
        let join = join::Join::read(args).map_err(fault)?;
        vm.charge_alloc(join.bytes().map_err(fault)?, line)?;
        return join.result().map_err(fault);
    }
    run(op, args).map_err(fault)
}

fn position(n: usize, v: &V) -> Checked<usize> {
    let i = number(v)?;
    let offset = usize::try_from(i.unsigned_abs()).unwrap_or(usize::MAX);
    Ok(if i < 0 {
        n.saturating_sub(offset)
    } else {
        n.min(offset)
    })
}
