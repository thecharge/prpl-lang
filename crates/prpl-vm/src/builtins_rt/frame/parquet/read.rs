//! Decode the requested leaves across successive pages and row groups.
use super::super::{assemble, bitmap, concat, make_column};
use super::{
    BAD, Checked, LIMIT, V, capacity,
    compact::{Fields, Input},
};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Leaf<'a> {
    name: &'a str,
    ty: usize,
    dtype: &'static str,
    optional: bool,
}
impl<'a> Leaf<'a> {
    fn read(field: &Fields<'a>) -> Checked<Self> {
        let name = field.name(4)?;
        let ty = field.int(1)?;
        let repeat = field.int(3)?;
        if name.is_empty() || repeat > 1 || field.has(5) {
            return Err(BAD);
        }
        let dtype = physical(ty)?;
        if ty == 6 {
            if !field.text_type()? {
                return Err(BAD);
            }
        } else if field.has(6) || field.has(10) {
            return Err(BAD);
        }
        Ok(Self {
            name,
            ty,
            dtype,
            optional: repeat == 1,
        })
    }
}

fn physical(ty: usize) -> Checked<&'static str> {
    Ok(match ty {
        0 => "bool",
        1 => "i32",
        2 => "i64",
        5 => "f64",
        6 => "text",
        _ => return Err(BAD),
    })
}

struct Builder<'a> {
    leaf: Leaf<'a>,
    cells: Vec<V>,
    flags: Vec<bool>,
}
fn levels(body: &mut Input<'_>, n: usize, flags: &mut Vec<bool>) -> Checked<()> {
    let size = body.len32()?;
    let mut stream = Input(body.take(size)?);
    let end = flags.len() + n;
    while flags.len() < end {
        let tag = stream.var()?;
        let count = tag >> 1;
        if count == 0 {
            return Err(BAD);
        }
        let left = end - flags.len();
        if tag & 1 == 0 {
            let value = stream.byte()?;
            if value > 1 || count > left {
                return Err(BAD);
            }
            flags.resize(flags.len() + count, value == 1);
        } else {
            if count > left.div_ceil(8) {
                return Err(BAD);
            }
            let data = stream.take(count)?;
            flags.extend((0..left.min(count * 8)).map(|i| data[i / 8] & (1 << (i % 8)) != 0));
        }
    }
    if !stream.0.is_empty() {
        return Err(BAD);
    }
    Ok(())
}

fn scalar(data: &mut Input<'_>, ty: usize) -> Checked<V> {
    match ty {
        1 => Ok(V::Int(i64::from(i32::from_le_bytes(data.array()?)))),
        2 => Ok(V::Int(i64::from_le_bytes(data.array()?))),
        5 => Ok(V::Float(f64::from_le_bytes(data.array()?))),
        6 => {
            let len = data.len32()?;
            Ok(V::Text(Input::string(data.take(len)?)?.to_owned()))
        }
        _ => Err(BAD),
    }
}

impl Builder<'_> {
    fn values(&mut self, mut body: Input<'_>, n: usize) -> Checked<()> {
        let start = self.flags.len();
        if self.leaf.optional {
            levels(&mut body, n, &mut self.flags)?;
        } else {
            self.flags.resize(start + n, true);
        }
        let (mut bits, mut pos) = (0u8, 0);
        for &valid in &self.flags[start..] {
            let cell = if !valid {
                concat::placeholder(self.leaf.dtype)
            } else if self.leaf.ty == 0 {
                if pos % 8 == 0 {
                    bits = body.byte()?;
                }
                pos += 1;
                let b = bits & 1 != 0;
                bits >>= 1;
                V::Bool(b)
            } else {
                scalar(&mut body, self.leaf.ty)?
            };
            self.cells.push(cell);
        }
        if !body.0.is_empty() {
            return Err(BAD);
        }
        Ok(())
    }
    fn page_size(page: &Fields<'_>) -> Checked<usize> {
        let size = page.int(3)?;
        if page.int(1)? != 0 || page.int(2)? != size || page.has(4) {
            return Err(BAD);
        }
        Ok(size)
    }
    fn pages(&mut self, mut data: Input<'_>, mut rows: usize) -> Checked<()> {
        while rows > 0 {
            let page = data.fields()?;
            let size = Self::page_size(&page)?;
            let header = page.nested(5)?;
            let n = header.int(1)?;
            if n == 0 || n > rows || header.int(2)? != 0 || header.int(3)? != 3 {
                return Err(BAD);
            }
            self.values(Input(data.take(size)?), n)?;
            rows -= n;
        }
        if !data.0.is_empty() {
            return Err(BAD);
        }
        Ok(())
    }
    fn chunk(&mut self, src: &[u8], chunk: &Fields<'_>, rows: usize) -> Checked<()> {
        if chunk.has(1) || chunk.has(8) || chunk.has(9) {
            return Err(BAD);
        }
        let meta = chunk.nested(3)?;
        if meta.int(1)? != self.leaf.ty
            || meta.path()? != self.leaf.name
            || meta.int(4)? != 0
            || meta.has(11)
        {
            return Err(BAD);
        }
        self.decode(src, &meta, rows)
    }
    fn decode(&mut self, src: &[u8], meta: &Fields<'_>, rows: usize) -> Checked<()> {
        let start = meta.long(9)?;
        let size = meta.long(7)?;
        if start < 4 || meta.long(5)? != rows || meta.long(6)? != size {
            return Err(BAD);
        }
        let bytes = src.get(start..).and_then(|b| b.get(..size)).ok_or(BAD)?;
        self.pages(Input(bytes), rows)
    }
    fn finish(self) -> V {
        make_column(
            self.leaf.name,
            self.leaf.dtype,
            V::List(self.cells),
            bitmap(self.flags.into_iter()),
        )
    }
}

pub(super) struct File<'a> {
    src: &'a [u8],
    cols: Vec<Leaf<'a>>,
    selected: BTreeMap<usize, usize>,
    groups: (usize, Input<'a>),
    rows: usize,
}
fn footer(bytes: &[u8]) -> Checked<(&[u8], Fields<'_>)> {
    if bytes.len() < 12 || !bytes.starts_with(b"PAR1") || !bytes.ends_with(b"PAR1") {
        return Err(BAD);
    }
    let end = bytes.len() - 8;
    let size = Input(&bytes[end..]).len32()?;
    let start = end.checked_sub(size).filter(|n| *n >= 4).ok_or(BAD)?;
    let mut input = Input(&bytes[start..end]);
    let fields = input.fields()?;
    if !input.0.is_empty() || fields.has(8) || !matches!(fields.int(1)?, 1 | 2) {
        return Err(BAD);
    }
    Ok((&bytes[..start], fields))
}
fn schema<'a>(fields: &Fields<'a>) -> Checked<Vec<Leaf<'a>>> {
    let (n, mut schema) = fields.list(2)?;
    if !(2..=65537).contains(&n) || schema.fields()?.int(5)? != n - 1 {
        return Err(BAD);
    }
    (1..n).map(|_| Leaf::read(&schema.fields()?)).collect()
}

impl<'a> File<'a> {
    pub(super) fn open(bytes: &'a [u8], names: &[&str]) -> Checked<Self> {
        let (src, fields) = footer(bytes)?;
        let cols = schema(&fields)?;
        let lookup: BTreeMap<_, _> = cols.iter().enumerate().map(|(i, c)| (c.name, i)).collect();
        if lookup.len() != cols.len() {
            return Err(BAD);
        }
        let selected = if names.is_empty() {
            (0..cols.len()).map(|i| (i, i)).collect()
        } else {
            names
                .iter()
                .enumerate()
                .map(|(slot, name)| Ok((*lookup.get(name).ok_or(BAD)?, slot)))
                .collect::<Checked<BTreeMap<_, _>>>()?
        };
        let rows = fields.long(3)?;
        capacity(rows, selected.len())?;
        let groups = fields.list(4)?;
        Ok(Self {
            src,
            cols,
            selected,
            groups,
            rows,
        })
    }
    pub(super) fn bytes(&self) -> Checked<u64> {
        let stride = (self.selected.len() + 1) * (size_of::<V>() + 1);
        u64::try_from(self.rows.checked_mul(stride).ok_or(LIMIT)?).map_err(|_| LIMIT)
    }
    pub(super) fn read(self) -> Checked<V> {
        let mut out: Vec<_> = self
            .selected
            .keys()
            .map(|&i| Builder {
                leaf: self.cols[i],
                cells: Vec::new(),
                flags: Vec::new(),
            })
            .collect();
        let (count, mut groups) = self.groups;
        let mut remaining = self.rows;
        for _ in 0..count {
            let group = groups.fields()?;
            let n = group.long(3)?;
            remaining = remaining.checked_sub(n).ok_or(BAD)?;
            let (width, mut columns) = group.list(1)?;
            if width != self.cols.len() {
                return Err(BAD);
            }
            let mut selected = out.iter_mut();
            for i in 0..width {
                let chunk = columns.fields()?;
                if self.selected.contains_key(&i) {
                    selected.next().ok_or(BAD)?.chunk(self.src, &chunk, n)?;
                }
            }
        }
        if remaining != 0 {
            return Err(BAD);
        }
        let mut cols = vec![V::Null; out.len()];
        for (&slot, builder) in self.selected.values().zip(out) {
            cols[slot] = builder.finish();
        }
        let labels = (0..self.rows)
            .map(|i| i64::try_from(i).map(V::Int).map_err(|_| BAD))
            .collect::<Checked<_>>()?;
        assemble(V::List(labels), cols)
    }
}
