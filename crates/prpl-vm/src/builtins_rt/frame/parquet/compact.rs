//! Read compact fields without allocating unknown metadata or following external paths.
use super::{BAD, Checked};

#[derive(Clone, Copy)]
pub(super) struct Input<'a>(pub(super) &'a [u8]);
#[derive(Clone, Copy)]
struct Field<'a> {
    kind: u8,
    body: Input<'a>,
}
pub(super) struct Fields<'a>([Option<Field<'a>>; 16]);

impl<'a> Input<'a> {
    pub(super) fn take(&mut self, len: usize) -> Checked<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(len).ok_or(BAD)?;
        self.0 = tail;
        Ok(head)
    }
    pub(super) fn array<const N: usize>(&mut self) -> Checked<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| BAD)
    }
    pub(super) fn byte(&mut self) -> Checked<u8> {
        Ok(self.take(1)?[0])
    }
    pub(super) fn len32(&mut self) -> Checked<usize> {
        usize::try_from(u32::from_le_bytes(self.array()?)).map_err(|_| BAD)
    }
    pub(super) fn var(&mut self) -> Checked<usize> {
        let mut result = 0usize;
        for shift in (0..usize::BITS).step_by(7) {
            let next = self.byte()?;
            let payload = usize::from(next & 127);
            if payload > usize::MAX >> shift {
                return Err(BAD);
            }
            result |= payload << shift;
            if next < 128 {
                return Ok(result);
            }
        }
        Err(BAD)
    }
    fn positive(&mut self) -> Checked<usize> {
        let raw = self.var()?;
        if raw & 1 != 0 {
            return Err(BAD);
        }
        Ok(raw >> 1)
    }
    fn binary(&mut self) -> Checked<&'a [u8]> {
        let n = self.var()?;
        self.take(n)
    }
    pub(super) fn string(data: &'a [u8]) -> Checked<&'a str> {
        if data.contains(&0) {
            return Err(BAD);
        }
        std::str::from_utf8(data).map_err(|_| BAD)
    }
    fn sequence(&mut self) -> Checked<(u8, usize)> {
        let header = self.byte()?;
        let n = if header >= 240 {
            self.var()?
        } else {
            usize::from(header >> 4)
        };
        if n > self.0.len() {
            return Err(BAD);
        }
        Ok((header & 15, n))
    }
    fn skip(&mut self, kind: u8, depth: usize) -> Checked<()> {
        if depth >= 24 {
            return Err(BAD);
        }
        match kind {
            1 | 2 => {}
            3 => {
                self.take(1)?;
            }
            4..=6 => {
                self.var()?;
            }
            7 => {
                self.take(8)?;
            }
            8 => {
                self.binary()?;
            }
            9 | 10 => self.skip_sequence(depth)?,
            12 => {
                self.scan(depth + 1, None)?;
            }
            _ => return Err(BAD),
        }
        Ok(())
    }
    fn skip_sequence(&mut self, depth: usize) -> Checked<()> {
        let (ty, count) = self.sequence()?;
        if ty <= 2 {
            return Err(BAD);
        }
        for _ in 0..count {
            self.skip(ty, depth + 1)?;
        }
        Ok(())
    }
    fn scan(&mut self, depth: usize, mut fields: Option<&mut Fields<'a>>) -> Checked<()> {
        let mut previous = 0;
        loop {
            let tag = self.byte()?;
            if tag == 0 {
                return Ok(());
            }
            let id = if tag < 16 {
                self.positive()?
            } else {
                previous + usize::from(tag >> 4)
            };
            if id <= previous || id > 32767 {
                return Err(BAD);
            }
            previous = id;
            let kind = tag & 15;
            let body = *self;
            self.skip(kind, depth)?;
            if let Some(slot) = fields.as_mut().and_then(|f| f.0.get_mut(id)) {
                *slot = Some(Field { kind, body });
            }
        }
    }
    pub(super) fn fields(&mut self) -> Checked<Fields<'a>> {
        let mut result = Fields([None; 16]);
        self.scan(0, Some(&mut result))?;
        Ok(result)
    }
}
impl<'a> Fields<'a> {
    pub(super) fn has(&self, id: usize) -> bool {
        self.0[id].is_some()
    }
    fn input(&self, id: usize, kind: u8) -> Checked<Input<'a>> {
        let f = self.0[id].ok_or(BAD)?;
        if f.kind != kind {
            return Err(BAD);
        }
        Ok(f.body)
    }
    pub(super) fn int(&self, id: usize) -> Checked<usize> {
        let value = self.input(id, 5)?.positive()?;
        i32::try_from(value).map_err(|_| BAD)?;
        Ok(value)
    }
    pub(super) fn text_type(&self) -> Checked<bool> {
        if self.has(6) && self.int(6)? != 0 {
            return Ok(false);
        }
        if !self.has(10) {
            return Ok(self.has(6));
        }
        // A STRING union contains only field 1, an empty struct, then STOP.
        Ok(self.input(10, 12)?.array::<3>()? == [0x1c, 0, 0])
    }
    pub(super) fn long(&self, id: usize) -> Checked<usize> {
        self.input(id, 6)?.positive()
    }
    pub(super) fn name(&self, id: usize) -> Checked<&'a str> {
        Input::string(self.input(id, 8)?.binary()?)
    }
    pub(super) fn nested(&self, id: usize) -> Checked<Fields<'a>> {
        self.input(id, 12)?.fields()
    }
    pub(super) fn list(&self, id: usize) -> Checked<(usize, Input<'a>)> {
        let mut data = self.input(id, 9)?;
        let (kind, n) = data.sequence()?;
        if kind != 12 {
            return Err(BAD);
        }
        Ok((n, data))
    }
    pub(super) fn path(&self) -> Checked<&'a str> {
        let mut data = self.input(3, 9)?;
        if data.sequence()? != (8, 1) {
            return Err(BAD);
        }
        Input::string(data.binary()?)
    }
}
