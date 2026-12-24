//! Numeric NPY 1.0 header exchange. No expressions are evaluated.
use super::{ArrayError as Error, DType, Layout, MAX_RANK};

const MAGIC: &[u8; 8] = b"\x93NUMPY\x01\x00";
const TYPES: &[(DType, &str)] = &[
    (DType::I8, "|i1"),
    (DType::U8, "|u1"),
    (DType::I16, "<i2"),
    (DType::U16, "<u2"),
    (DType::I32, "<i4"),
    (DType::U32, "<u4"),
    (DType::I64, "<i8"),
    (DType::F32, "<f4"),
    (DType::F64, "<f8"),
];

/// A validated, dense array header. Decode the payload only after validation.
pub struct Npy {
    /// Logical output layout.
    pub layout: Layout,
    /// Reverse each cell before reading it as little endian.
    pub big_endian: bool,
}

impl Npy {
    /// Emit a complete prefix, including the version, length and final newline.
    pub fn header(layout: &Layout) -> Result<Vec<u8>, Error> {
        let (_, desc) = TYPES
            .iter()
            .find(|(kind, _)| *kind == layout.dtype())
            .ok_or(Error::Npy)?;
        let mut shape = layout
            .shape()
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        if layout.shape().len() == 1 {
            shape.push(',');
        }
        let dict = format!("{{'descr': '{desc}', 'fortran_order': False, 'shape': ({shape}), }}");
        let size = (11 + dict.len()).next_multiple_of(64);
        let mut result = MAGIC.to_vec();
        result.extend(
            u16::try_from(size - 10)
                .map_err(|_| Error::Npy)?
                .to_le_bytes(),
        );
        result.extend_from_slice(dict.as_bytes());
        result.resize(size - 1, b' ');
        result.push(b'\n');
        Ok(result)
    }

    /// Check magic, version, bounded header size and alignment.
    pub fn prefix(bytes: &[u8]) -> Result<usize, Error> {
        if bytes.len() != 10 || &bytes[..8] != MAGIC {
            return Err(Error::Npy);
        }
        let len = usize::from(u16::from_le_bytes([bytes[8], bytes[9]]));
        if len > 4096 || !(10 + len).is_multiple_of(16) {
            return Err(Error::Npy);
        }
        Ok(len)
    }

    /// Accept only a complete numeric header with an exact payload size.
    pub fn parse(header: &[u8], payload: usize) -> Result<Self, Error> {
        if header.len() > 4096 || !header.is_ascii() {
            return Err(Error::Npy);
        }
        let text = std::str::from_utf8(header).map_err(|_| Error::Npy)?;
        let mut cursor = Cursor(text.strip_suffix('\n').ok_or(Error::Npy)?);
        let ((dtype, big_endian), shape) = cursor.fields().ok_or(Error::Npy)?;
        let layout = Layout::from_shape(dtype, &shape).map_err(|_| Error::Npy)?;
        let width = usize::try_from(dtype.bytes()).map_err(|_| Error::Npy)?;
        if layout.count().checked_mul(width) != Some(payload) {
            return Err(Error::Npy);
        }
        Ok(Self { layout, big_endian })
    }
}

#[derive(Default)]
struct Fields {
    dtype: Option<(DType, bool)>,
    shape: Option<Vec<usize>>,
    row_order: bool,
}

struct Cursor<'a>(&'a str);
impl<'a> Cursor<'a> {
    fn spaces(&mut self) {
        self.0 = self.0.trim_start_matches(' ');
    }
    fn token(&mut self, s: &str) -> Option<()> {
        self.spaces();
        self.0 = self.0.strip_prefix(s)?;
        Some(())
    }
    fn string(&mut self) -> Option<&'a str> {
        self.spaces();
        let quote = self
            .0
            .chars()
            .next()
            .filter(|ch| matches!(ch, '\'' | '"'))?;
        let (s, rest) = self.0[1..].split_once(quote)?;
        self.0 = rest;
        Some(s)
    }
    fn dtype(&mut self) -> Option<(DType, bool)> {
        let text = self.string()?;
        let big = text.starts_with('>');
        TYPES.iter().find_map(|&(kind, desc)| {
            let matches = text == desc || (big && desc.starts_with('<') && text[1..] == desc[1..]);
            matches.then_some((kind, big))
        })
    }
    fn shape(&mut self) -> Option<Vec<usize>> {
        let mut dims = Vec::new();
        self.token("(")?;
        while self.token(")").is_none() {
            if dims.len() == MAX_RANK {
                return None;
            }
            let n = self.0.bytes().take_while(u8::is_ascii_digit).count();
            if n == 0 || (n > 1 && self.0.starts_with('0')) {
                return None;
            }
            dims.push(self.0[..n].parse().ok()?);
            self.0 = &self.0[n..];
            if self.token(",").is_none() {
                if dims.len() < 2 {
                    return None;
                }
                self.token(")")?;
                break;
            }
        }
        Some(dims)
    }
    fn field(&mut self, fields: &mut Fields) -> Option<()> {
        let key = self.string()?;
        self.token(":")?;
        match key {
            "descr" if fields.dtype.is_none() => fields.dtype = Some(self.dtype()?),
            "shape" if fields.shape.is_none() => fields.shape = Some(self.shape()?),
            "fortran_order" if !fields.row_order => {
                self.token("False")?;
                fields.row_order = true;
            }
            _ => return None,
        }
        Some(())
    }
    fn fields(&mut self) -> Option<((DType, bool), Vec<usize>)> {
        let mut fields = Fields::default();
        self.token("{")?;
        for i in 0..3 {
            self.field(&mut fields)?;
            if self.token(",").is_none() && i < 2 {
                return None;
            }
        }
        self.token("}")?;
        self.spaces();
        self.0.is_empty().then_some((fields.dtype?, fields.shape?))
    }
}
