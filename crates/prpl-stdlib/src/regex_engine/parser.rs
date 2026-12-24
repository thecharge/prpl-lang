//! Compile regex syntax into the bounded Thompson program.
use super::{
    Inst,
    atoms::{Atom, Class},
};
use prpl_constants::regex::{REPEAT, escaped, flags, shorthand};

pub(super) fn compile(source: &str, fold: bool) -> Result<(Vec<Inst>, usize), String> {
    let mut parser = Parser {
        source,
        fold,
        bytes: source.as_bytes(),
        pos: 0,
        depth: 0,
        ranges: 0,
        insts: Vec::new(),
    };
    let frag = parser.parse_alt()?;
    if parser.pos != source.len() {
        return Err(parser.invalid());
    }
    parser.check_capacity()?;
    let end = parser.push(Inst::Match);
    parser.patch(&frag.outs, end);
    Ok((parser.insts, frag.start))
}

#[derive(Clone)]
struct Frag {
    start: usize,
    outs: Vec<(usize, bool)>,
}

struct Parser<'a> {
    source: &'a str,
    fold: bool,
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
    ranges: usize,
    insts: Vec<Inst>,
}

impl Parser<'_> {
    fn push(&mut self, inst: Inst) -> usize {
        let id = self.insts.len();
        self.insts.push(inst);
        id
    }

    fn patch(&mut self, outs: &[(usize, bool)], target: usize) {
        for &(id, is_second) in outs {
            match &mut self.insts[id] {
                Inst::Consume(_, _, nxt)
                | Inst::Boundary(_, nxt)
                | Inst::AnchorStart(nxt)
                | Inst::AnchorEnd(nxt) => *nxt = target,
                Inst::Split(a, b) => {
                    if is_second {
                        *b = target;
                    } else {
                        *a = target;
                    }
                }
                Inst::Match => {}
            }
        }
    }

    fn parse_alt(&mut self) -> Result<Frag, String> {
        let mut left = self.parse_concat()?;
        while self.bytes.get(self.pos) == Some(&b'|') {
            self.check_capacity()?;
            self.pos += 1;
            let right = self.parse_concat()?;
            let sp = self.push(Inst::Split(left.start, right.start));
            let mut outs = left.outs;
            outs.extend(right.outs);
            left = Frag { start: sp, outs };
        }
        Ok(left)
    }

    fn parse_concat(&mut self) -> Result<Frag, String> {
        let mut cur: Option<Frag> = None;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b == b')' || b == b'|' {
                break;
            }
            self.check_capacity()?;
            let next = self.parse_quantified()?;
            cur = Some(match cur {
                None => next,
                Some(prev) => {
                    self.patch(&prev.outs, next.start);
                    Frag {
                        start: prev.start,
                        outs: next.outs,
                    }
                }
            });
        }
        Ok(cur.unwrap_or_else(|| {
            let sp = self.push(Inst::Split(usize::MAX, usize::MAX));
            Frag {
                start: sp,
                outs: vec![(sp, false), (sp, true)],
            }
        }))
    }

    fn parse_quantified(&mut self) -> Result<Frag, String> {
        let atom_start_pos = self.pos;
        let mut frag = self.parse_atom()?;
        if let Some(&q) = self.bytes.get(self.pos) {
            match q {
                b'*' => {
                    self.pos += 1;
                    let sp = self.push(Inst::Split(frag.start, usize::MAX));
                    self.patch(&frag.outs, sp);
                    frag = Frag {
                        start: sp,
                        outs: vec![(sp, true)],
                    };
                }
                b'+' => {
                    self.pos += 1;
                    let sp = self.push(Inst::Split(frag.start, usize::MAX));
                    self.patch(&frag.outs, sp);
                    frag = Frag {
                        start: frag.start,
                        outs: vec![(sp, true)],
                    };
                }
                b'?' => {
                    self.pos += 1;
                    let sp = self.push(Inst::Split(frag.start, usize::MAX));
                    let mut outs = frag.outs;
                    outs.push((sp, true));
                    frag = Frag { start: sp, outs };
                }
                b'{' if self.bytes.get(self.pos + 1).is_some_and(u8::is_ascii_digit) => {
                    let Some((min_n, max_opt, after)) = parse_brace_quant(self.bytes, self.pos)
                    else {
                        return Err(self.invalid());
                    };

                    self.pos = after;
                    frag = self.expand_bounded_repeat(frag, atom_start_pos, min_n, max_opt)?;
                }
                _ => {}
            }
        }
        Ok(frag)
    }

    fn expand_bounded_repeat(
        &mut self,
        first: Frag,
        atom_start: usize,
        min: usize,
        max: Option<usize>,
    ) -> Result<Frag, String> {
        if max.unwrap_or(min) > prpl_constants::REGEX_STATES {
            return Err(prpl_diag::error_text!(regex_limit).to_owned());
        }
        let resume = self.pos;
        let mut acc: Option<Frag> = None;
        let mut initial = Some(first);
        for i in 0..max.unwrap_or(min + 1) {
            let mut item = if let Some(initial) = initial.take() {
                initial
            } else {
                self.check_capacity()?;
                self.pos = atom_start;
                self.parse_atom()?
            };
            if i >= min {
                let split = self.push(Inst::Split(item.start, usize::MAX));
                if max.is_none() {
                    self.patch(&item.outs, split);
                    item.outs.clear();
                }
                item.start = split;
                item.outs.push((split, true));
            }
            if let Some(prev) = acc {
                self.patch(&prev.outs, item.start);
                item.start = prev.start;
            }
            acc = Some(item);
        }
        self.pos = resume;
        Ok(acc.unwrap_or_else(|| {
            let sp = self.push(Inst::Split(usize::MAX, usize::MAX));
            Frag {
                start: sp,
                outs: vec![(sp, false), (sp, true)],
            }
        }))
    }

    fn invalid(&self) -> String {
        format!(prpl_diag::error_text!(regex_token), self.pos)
    }

    fn check_capacity(&self) -> Result<(), String> {
        if self.insts.len() >= prpl_constants::REGEX_STATES {
            Err(prpl_diag::error_text!(regex_limit).to_owned())
        } else {
            Ok(())
        }
    }

    fn scalar(&mut self) -> Result<char, String> {
        let c = self.source[self.pos..]
            .chars()
            .next()
            .ok_or(prpl_diag::error_text!(regex_end))?;
        self.pos += c.len_utf8();
        Ok(c)
    }

    fn take(&mut self, byte: u8) -> bool {
        if self.bytes.get(self.pos) == Some(&byte) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn parse_atom(&mut self) -> Result<Frag, String> {
        let c = self.scalar()?;
        let instruction = match c {
            '(' => return self.parse_group(),
            '^' => Inst::AnchorStart(usize::MAX),
            '$' => Inst::AnchorEnd(usize::MAX),
            '\\' if self.take(b'b') => Inst::Boundary(true, usize::MAX),
            '\\' if self.take(b'B') => Inst::Boundary(false, usize::MAX),
            other => {
                let atom = match other {
                    '[' => self.parse_class()?,
                    '.' => Atom::Dot,
                    '\\' => self.escape()?,
                    _ => self.literal(other)?,
                };
                Inst::Consume(atom, self.fold, usize::MAX)
            }
        };
        let start = self.push(instruction);
        Ok(Frag {
            start,
            outs: vec![(start, false)],
        })
    }

    fn literal(&self, c: char) -> Result<Atom, String> {
        let repeated = c.is_ascii() && flags(c as u8) & REPEAT != 0;
        let bounded = c == '{' && self.bytes.get(self.pos).is_some_and(u8::is_ascii_digit);
        if repeated || bounded {
            Err(self.invalid())
        } else {
            Ok(Atom::Literal(c))
        }
    }

    fn parse_group(&mut self) -> Result<Frag, String> {
        let outer = self.fold;
        if self.take(b'?') && !self.take(b':') {
            let enabled = !self.take(b'-');
            if !self.take(b'i') {
                return Err(self.invalid());
            }
            self.fold = enabled;
            if self.take(b')') {
                let start = self.push(Inst::Split(usize::MAX, usize::MAX));
                return Ok(Frag {
                    start,
                    outs: vec![(start, false), (start, true)],
                });
            }
            if !self.take(b':') {
                return Err(self.invalid());
            }
        }
        if self.depth >= prpl_constants::REGEX_DEPTH {
            return Err(prpl_diag::error_text!(regex_limit).to_owned());
        }
        self.depth += 1;
        let group = self.parse_alt()?;
        self.depth -= 1;
        self.fold = outer;
        if !self.take(b')') {
            return Err(prpl_diag::error_text!(regex_open_group).to_owned());
        }
        Ok(group)
    }

    fn escape(&mut self) -> Result<Atom, String> {
        let mut class = Class::default();
        if self.take_shorthand(&mut class) {
            Ok(Atom::Set(class))
        } else {
            Ok(Atom::Literal(self.escaped_scalar()?))
        }
    }

    fn take_shorthand(&mut self, class: &mut Class) -> bool {
        let Some(&next) = self.bytes.get(self.pos) else {
            return false;
        };
        let mask = shorthand(next);
        if mask == 0 {
            return false;
        }
        self.pos += 1;
        class.include(mask, next.is_ascii_uppercase());
        true
    }

    fn escaped_scalar(&mut self) -> Result<char, String> {
        let c = self.scalar()?;
        Ok(if c.is_ascii() {
            char::from(escaped(c as u8))
        } else {
            c
        })
    }

    fn insert_range(&mut self, class: &mut Class, lo: char, hi: char) -> Result<(), String> {
        if lo > hi {
            return Err(self.invalid());
        }
        if !hi.is_ascii() {
            self.ranges += 1;
            if self.ranges > prpl_constants::REGEX_STATES {
                return Err(prpl_diag::error_text!(regex_limit).to_owned());
            }
        }
        class.insert(lo, hi);
        Ok(())
    }

    fn parse_class(&mut self) -> Result<Atom, String> {
        let mut class = Class::default();
        class.negated = self.take(b'^');
        let mut first = true;
        while self.pos < self.bytes.len() {
            if !first && self.take(b']') {
                return Ok(Atom::Set(class));
            }
            first = false;
            let lo = if self.take(b'\\') {
                if self.take_shorthand(&mut class) {
                    continue;
                }
                self.escaped_scalar()?
            } else {
                self.scalar()?
            };
            let hi = if self.bytes.get(self.pos + 1).is_some_and(|b| *b != b']') && self.take(b'-')
            {
                if self.take(b'\\') {
                    self.escaped_scalar()?
                } else {
                    self.scalar()?
                }
            } else {
                lo
            };
            self.insert_range(&mut class, lo, hi)?;
        }
        Err(prpl_diag::error_text!(regex_open_class).to_owned())
    }
}

fn parse_brace_quant(bytes: &[u8], start: usize) -> Option<(usize, Option<usize>, usize)> {
    let mut i = start + 1;
    let mut min_n = 0usize;
    let mut has_min = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        min_n = min_n
            .saturating_mul(10)
            .saturating_add(usize::from(bytes[i] - b'0'));
        has_min = true;
        i += 1;
    }
    if !has_min || i >= bytes.len() {
        return None;
    }
    if bytes[i] == b'}' {
        return Some((min_n, Some(min_n), i + 1));
    }
    if bytes[i] != b',' {
        return None;
    }
    i += 1;
    if i < bytes.len() && bytes[i] == b'}' {
        return Some((min_n, None, i + 1));
    }
    let mut max_n = 0usize;
    let mut has_max = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        max_n = max_n
            .saturating_mul(10)
            .saturating_add(usize::from(bytes[i] - b'0'));
        has_max = true;
        i += 1;
    }
    if has_max && i < bytes.len() && bytes[i] == b'}' && max_n >= min_n {
        Some((min_n, Some(max_n), i + 1))
    } else {
        None
    }
}
