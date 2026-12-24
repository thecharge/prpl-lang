//! Plain optional leaves, little endian. One v1 data page per nonempty column.
use super::{BAD, Checked, Column, Frame, LIMIT, MAX_BYTES, V, capacity};

#[derive(Default)]
struct Output(Vec<u8>);
impl Output {
    fn append(&mut self, bytes: &[u8]) -> Checked<()> {
        if self.0.len().saturating_add(bytes.len()) > MAX_BYTES {
            return Err(LIMIT);
        }
        self.0.extend_from_slice(bytes);
        Ok(())
    }
    fn var(&mut self, mut n: usize) -> Checked<()> {
        while n >= 128 {
            self.append(&[n.to_le_bytes()[0] | 128])?;
            n >>= 7;
        }
        self.append(&[n.to_le_bytes()[0]])
    }
    // Compact field headers contain a field-id delta and a wire type.
    fn num(&mut self, tag: u8, n: usize) -> Checked<()> {
        self.append(&[tag])?;
        self.var(n.checked_mul(2).ok_or(LIMIT)?)
    }
    fn string(&mut self, s: &str) -> Checked<()> {
        if s.contains('\0') {
            return Err(BAD);
        }
        self.var(s.len())?;
        self.append(s.as_bytes())
    }
    fn structs(&mut self, n: usize) -> Checked<()> {
        let len = u8::try_from(n.min(15)).map_err(|_| LIMIT)?;
        self.append(&[0x19, len << 4 | 0x0c])?;
        if n >= 15 {
            self.var(n)?;
        }
        Ok(())
    }
    fn u32(&mut self, n: usize) -> Checked<()> {
        self.append(&u32::try_from(n).map_err(|_| LIMIT)?.to_le_bytes())
    }
    fn scalar(&mut self, v: &V, dtype: &str) -> Checked<()> {
        match v {
            V::Int(n) if dtype == "i32" => {
                self.append(&i32::try_from(*n).map_err(|_| BAD)?.to_le_bytes())
            }
            V::Int(n) => self.append(&n.to_le_bytes()),
            V::Float(x) => self.append(&x.to_le_bytes()),
            V::Text(s) | V::JsonText(s) if !s.contains('\0') => {
                self.u32(s.len())?;
                self.append(s.as_bytes())
            }
            _ => Err(BAD),
        }
    }
    fn bitmap(&mut self, c: Column<'_>) -> Checked<()> {
        // One bit-packed hybrid run. The bitmap already has zero padding.
        self.u32(0)?;
        self.var(c.bits.len() * 2 + 1)?;
        for byte in c.bits {
            let V::Int(n) = byte else {
                return Err(BAD);
            };
            self.append(&[u8::try_from(*n).map_err(|_| BAD)?])?;
        }
        let len = u32::try_from(self.0.len() - 4).map_err(|_| LIMIT)?;
        self.0[..4].copy_from_slice(&len.to_le_bytes());
        Ok(())
    }
    fn payload(&mut self, c: Column<'_>) -> Checked<()> {
        self.bitmap(c)?;
        let (mut bits, mut pos) = (0u8, 0);
        for (i, v) in c.data.iter().enumerate() {
            if !c.valid(i) {
                continue;
            }
            if let V::Bool(b) = v {
                bits |= u8::from(*b) << pos;
                pos += 1;
                if pos == 8 {
                    self.append(&[bits])?;
                    bits = 0;
                    pos = 0;
                }
            } else {
                self.scalar(v, c.dtype)?;
            }
        }
        if pos > 0 {
            self.append(&[bits])?;
        }
        Ok(())
    }
    fn page(&mut self, c: Column<'_>) -> Checked<(usize, usize)> {
        let start = self.0.len();
        let mut body = Self::default();
        body.payload(c)?;
        self.num(0x15, 0)?;
        self.num(0x15, body.0.len())?;
        self.num(0x15, body.0.len())?;
        self.append(&[0x2c])?;
        self.num(0x15, c.data.len())?;
        self.num(0x15, 0)?;
        self.num(0x15, 3)?;
        self.num(0x15, 3)?;
        self.append(&[0, 0])?;
        self.append(&body.0)?;
        Ok((start, self.0.len() - start))
    }
    fn schema(&mut self, cols: &[Column<'_>]) -> Checked<()> {
        self.num(0x15, 1)?;
        self.structs(cols.len() + 1)?;
        self.append(&[0x48])?;
        self.string("schema")?;
        self.num(0x15, cols.len())?;
        self.append(&[0])?;
        cols.iter().try_for_each(|c| self.leaf(c))
    }
    fn leaf(&mut self, c: &Column<'_>) -> Checked<()> {
        self.num(0x15, physical(c.dtype)?)?;
        self.num(0x25, 1)?;
        self.append(&[0x18])?;
        self.string(c.name)?;
        if c.dtype == "text" {
            self.num(0x25, 0)?;
        }
        self.append(&[0])
    }
    fn chunk(&mut self, c: Column<'_>, (offset, len): (usize, usize)) -> Checked<()> {
        self.num(0x26, 0)?;
        self.append(&[0x1c])?;
        self.num(0x15, physical(c.dtype)?)?;
        // Encodings [PLAIN, RLE] and a single path component.
        self.append(&[0x19, 0x25, 0, 6, 0x19, 0x18])?;
        self.string(c.name)?;
        self.num(0x15, 0)?;
        self.num(0x16, c.data.len())?;
        self.num(0x16, len)?;
        self.num(0x16, len)?;
        self.num(0x26, offset)?;
        self.append(&[0, 0])
    }
}
fn physical(dtype: &str) -> Checked<usize> {
    match dtype {
        "bool" => Ok(0),
        "i32" => Ok(1),
        "i64" => Ok(2),
        "f64" => Ok(5),
        "text" => Ok(6),
        _ => Err(BAD),
    }
}
pub(super) fn write(frame: &Frame<'_>) -> Checked<Vec<u8>> {
    let mut out = Output::default();
    let rows = frame.labels.len();
    let cols = &frame.cols;
    capacity(rows, cols.len())?;
    if cols.iter().any(|c| c.name.is_empty()) {
        return Err(BAD);
    }
    out.append(b"PAR1")?;
    let mut chunks = Vec::new();
    if rows != 0 {
        for &c in cols {
            chunks.push(out.page(c)?);
        }
    }
    finish(out, cols, chunks, rows)
}
fn finish(
    mut out: Output,
    cols: &[Column<'_>],
    chunks: Vec<(usize, usize)>,
    rows: usize,
) -> Checked<Vec<u8>> {
    let footer = out.0.len();
    out.schema(cols)?;
    out.num(0x16, rows)?;
    out.structs(usize::from(rows != 0))?;
    if rows != 0 {
        out.structs(cols.len())?;
        for (&c, chunk) in cols.iter().zip(chunks) {
            out.chunk(c, chunk)?;
        }
        out.num(0x16, footer - 4)?;
        out.num(0x16, rows)?;
        out.append(&[0])?;
    }
    out.append(&[0])?;
    out.u32(out.0.len() - footer)?;
    out.append(b"PAR1")?;
    Ok(out.0)
}
