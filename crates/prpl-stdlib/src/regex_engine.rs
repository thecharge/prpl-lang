//! Guaranteed linear-time `O(N * M)` Thompson NFA regular expression engine (`std/regex`).
//!
//! Zero `unsafe`, zero exponential backtracking (100% immune to `ReDoS` patterns like
//! `(a+)+b` or `a?{25}a{25}`). Shared across `prpl-vm` and the Browser WASM IDE.

/// One NFA bytecode state.
#[derive(Debug, Clone)]
enum Inst {
    Byte(u8, usize),
    Any(usize),
    Class {
        negated: bool,
        bits: [u64; 4],
        next: usize,
    },
    AnchorStart(usize),
    AnchorEnd(usize),
    Split(usize, usize),
    Match,
}

impl Inst {
    fn transition(&self, byte: u8, ignore_case: bool) -> Option<usize> {
        match self {
            Self::Byte(want, target) if byte_eq(byte, *want, ignore_case) => Some(*target),
            Self::Any(target) if byte != b'\n' => Some(*target),
            Self::Class {
                negated,
                bits,
                next,
            } if class_matches(bits, *negated, byte, ignore_case) => Some(*next),
            _ => None,
        }
    }
}

/// Compiled linear-time Thompson NFA regular expression.
#[derive(Debug, Clone)]
pub struct Regex {
    insts: Vec<Inst>,
    start: usize,
    ignore_case: bool,
    literal: Option<Vec<u8>>,
}

impl Regex {
    /// Compile `pattern` into a linear-time NFA.
    pub fn compile(pattern: &str, ignore_case: bool) -> Result<Self, String> {
        let mut p = Parser {
            bytes: pattern.as_bytes(),
            pos: 0,
            depth: 0,
            insts: Vec::new(),
        };
        let frag = p.parse_alt()?;
        if p.pos < p.bytes.len() {
            return Err(format!(prpl_diag::error_text!(regex_token), p.pos));
        }
        let match_id = p.push(Inst::Match);
        p.patch(&frag.outs, match_id);
        let literal = extract_pure_literal(pattern, ignore_case);
        Ok(Self {
            insts: p.insts,
            start: frag.start,
            ignore_case,
            literal,
        })
    }

    /// Return true if `haystack` contains any match for this regex (strict `O(N * M)`).
    pub fn is_match(&self, haystack: &str) -> bool {
        let bytes = haystack.as_bytes();
        if let Some(ref lit) = self.literal {
            return contains_bytes(bytes, lit, self.ignore_case);
        }
        if let Some(hit) = self.is_match_lazy_dfa(bytes) {
            return hit;
        }
        self.find_first_at(bytes).is_some()
    }

    /// Replace all non-overlapping matches in `haystack` with `replacement`.
    pub fn replace_all(&self, haystack: &str, replacement: &str) -> String {
        let bytes = haystack.as_bytes();
        let mut out = String::with_capacity(haystack.len());
        let mut pos = 0usize;
        let mut last = 0usize;
        while pos <= bytes.len() {
            let Some((s, e)) = self.find_from(bytes, pos) else {
                break;
            };
            if let Ok(prefix) = std::str::from_utf8(&bytes[last..s]) {
                out.push_str(prefix);
            }
            out.push_str(replacement);
            last = e;
            pos = if e > s { e } else { e + 1 };
        }
        if let Ok(tail) = std::str::from_utf8(&bytes[last..]) {
            out.push_str(tail);
        }
        out
    }

    /// Split `haystack` around all non-overlapping matches of this regex.
    pub fn split<'a>(&self, haystack: &'a str) -> Vec<&'a str> {
        let bytes = haystack.as_bytes();
        let mut out = Vec::new();
        let mut pos = 0usize;
        let mut last = 0usize;
        while pos <= bytes.len() {
            let Some((s, e)) = self.find_from(bytes, pos) else {
                break;
            };
            if let Ok(part) = std::str::from_utf8(&bytes[last..s]) {
                out.push(part);
            }
            last = e;
            pos = if e > s { e } else { e + 1 };
        }
        if let Ok(tail) = std::str::from_utf8(&bytes[last..]) {
            out.push(tail);
        }
        out
    }

    fn is_match_lazy_dfa(&self, hay: &[u8]) -> Option<bool> {
        const CACHE_SIZE: usize = 512;
        if self.insts.len() > 64
            || self
                .insts
                .iter()
                .any(|i| matches!(i, Inst::AnchorStart(_) | Inst::AnchorEnd(_)))
        {
            return None;
        }
        let match_mask = self.match_bitmask();
        let start_mask = self.epsilon_mask(1u64 << self.start);
        if (start_mask & match_mask) != 0 {
            return Some(true);
        }
        let mut cache: [(u64, u16, u64); CACHE_SIZE] = [(0, 0xFFFF, 0); CACHE_SIZE];
        let mut state = start_mask;
        for &b in hay {
            let key_state = state | start_mask;
            let slot = usize::try_from(
                (key_state.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(b))
                    & ((CACHE_SIZE as u64) - 1),
            )
            .unwrap_or(0);
            let next = if cache[slot].0 == key_state && cache[slot].1 == u16::from(b) {
                cache[slot].2
            } else {
                let computed = self.step_mask(key_state, b);
                cache[slot] = (key_state, u16::from(b), computed);
                computed
            };
            if (next & match_mask) != 0 {
                return Some(true);
            }
            state = next;
        }
        Some(false)
    }

    fn match_bitmask(&self) -> u64 {
        let mut m = 0u64;
        for (i, inst) in self.insts.iter().enumerate() {
            if matches!(inst, Inst::Match) {
                m |= 1u64 << i;
            }
        }
        m
    }

    fn epsilon_mask(&self, mut mask: u64) -> u64 {
        let mut work = mask;
        while work != 0 {
            let idx = work.trailing_zeros() as usize;
            work &= work - 1;
            if let Inst::Split(a, b) = self.insts[idx] {
                for target in [a, b] {
                    let bit = 1u64 << target;
                    if (mask & bit) == 0 {
                        mask |= bit;
                        work |= bit;
                    }
                }
            }
        }
        mask
    }

    fn step_mask(&self, mut state: u64, byte: u8) -> u64 {
        let mut next = 0u64;
        while state != 0 {
            let idx = state.trailing_zeros() as usize;
            state &= state - 1;
            if let Some(target) = self.insts[idx].transition(byte, self.ignore_case) {
                next |= 1u64 << target;
            }
        }
        self.epsilon_mask(next)
    }

    /// Return all non-overlapping matched slices in `haystack`.
    pub fn find_all<'a>(&self, haystack: &'a str) -> Vec<&'a str> {
        let bytes = haystack.as_bytes();
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos <= bytes.len() {
            let Some((s, e)) = self.find_from(bytes, pos) else {
                break;
            };
            if let Ok(slice) = std::str::from_utf8(&bytes[s..e]) {
                out.push(slice);
            }
            pos = if e > s { e } else { e + 1 };
        }
        out
    }

    fn find_first_at(&self, hay: &[u8]) -> Option<(usize, usize)> {
        self.find_from(hay, 0)
    }

    fn find_from(&self, hay: &[u8], from: usize) -> Option<(usize, usize)> {
        let n = self.insts.len();
        let mut cur: Vec<Option<usize>> = vec![None; n];
        let mut next: Vec<Option<usize>> = vec![None; n];
        let mut best: Option<(usize, usize)> = None;

        for pos in from..=hay.len() {
            if best.is_none() {
                self.add_state(&mut cur, self.start, pos, hay, pos);
            }
            if let Some(st) = cur.iter().enumerate().find_map(|(idx, s)| {
                matches!(self.insts[idx], Inst::Match)
                    .then_some(*s)
                    .flatten()
            }) {
                best = Some((st, pos));
            }
            if pos == hay.len() {
                break;
            }
            let b = hay[pos];
            next.fill(None);
            let mut any_next = false;
            for (idx, start_opt) in cur.iter().enumerate() {
                let Some(st) = *start_opt else { continue };
                if let Some((best_s, _)) = best
                    && st > best_s
                {
                    continue;
                }
                if let Some(target) = self.insts[idx].transition(b, self.ignore_case) {
                    self.add_state(&mut next, target, st, hay, pos + 1);
                    any_next = true;
                }
            }
            std::mem::swap(&mut cur, &mut next);
            if best.is_some() && !any_next {
                break;
            }
        }
        best
    }

    fn add_state(
        &self,
        slots: &mut [Option<usize>],
        pc: usize,
        start: usize,
        hay: &[u8],
        pos: usize,
    ) {
        let mut stack = vec![pc];
        while let Some(s) = stack.pop() {
            if slots[s].is_some_and(|prev| prev <= start) {
                continue;
            }
            slots[s] = Some(start);
            match self.insts[s] {
                Inst::Split(a, b) => {
                    stack.push(b);
                    stack.push(a);
                }
                Inst::AnchorStart(nxt)
                    if pos == 0 || hay.get(pos.wrapping_sub(1)) == Some(&b'\n') =>
                {
                    stack.push(nxt);
                }
                Inst::AnchorEnd(nxt) if pos == hay.len() || hay.get(pos) == Some(&b'\n') => {
                    stack.push(nxt);
                }
                _ => {}
            }
        }
    }
}

fn byte_eq(a: u8, b: u8, icase: bool) -> bool {
    if icase {
        a.eq_ignore_ascii_case(&b)
    } else {
        a == b
    }
}

fn class_matches(bits: &[u64; 4], negated: bool, b: u8, icase: bool) -> bool {
    let hit = bit_get(bits, b)
        || (icase
            && (bit_get(bits, b.to_ascii_lowercase()) || bit_get(bits, b.to_ascii_uppercase())));
    if negated { !hit } else { hit }
}

fn bit_set(bits: &mut [u64; 4], b: u8) {
    bits[(b >> 6) as usize] |= 1u64 << (b & 63);
}

fn bit_get(bits: &[u64; 4], b: u8) -> bool {
    (bits[(b >> 6) as usize] & (1u64 << (b & 63))) != 0
}

fn extract_pure_literal(pat: &str, ignore_case: bool) -> Option<Vec<u8>> {
    if pat.bytes().any(|b| {
        matches!(
            b,
            b'.' | b'^'
                | b'$'
                | b'*'
                | b'+'
                | b'?'
                | b'('
                | b')'
                | b'['
                | b']'
                | b'{'
                | b'}'
                | b'|'
                | b'\\'
        )
    }) {
        return None;
    }
    if ignore_case {
        Some(pat.bytes().map(|b| b.to_ascii_lowercase()).collect())
    } else {
        Some(pat.as_bytes().to_vec())
    }
}

/// Fast substring search (case-sensitive or ASCII case-insensitive).
pub fn contains_bytes(hay: &[u8], needle: &[u8], ignore_case: bool) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > hay.len() {
        return false;
    }
    if !ignore_case {
        return hay.windows(needle.len()).any(|w| w == needle);
    }
    hay.windows(needle.len()).any(|w| {
        w.iter()
            .zip(needle)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
    })
}

#[derive(Clone)]
struct Frag {
    start: usize,
    outs: Vec<(usize, bool)>,
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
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
                Inst::Byte(_, nxt)
                | Inst::Any(nxt)
                | Inst::Class { next: nxt, .. }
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
        while let Some(&q) = self.bytes.get(self.pos) {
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
                b'{' => {
                    let Some((min_n, max_opt, after)) = parse_brace_quant(self.bytes, self.pos)
                    else {
                        break;
                    };
                    let atom_end_pos = self.pos;
                    self.pos = after;
                    frag =
                        self.expand_bounded_repeat(atom_start_pos, atom_end_pos, min_n, max_opt)?;
                }
                _ => break,
            }
        }
        Ok(frag)
    }

    fn expand_bounded_repeat(
        &mut self,
        atom_start: usize,
        atom_end: usize,
        min_n: usize,
        max_opt: Option<usize>,
    ) -> Result<Frag, String> {
        if max_opt.unwrap_or(min_n) > prpl_constants::REGEX_STATES {
            return Err(prpl_diag::error_text!(regex_limit).to_owned());
        }
        let saved_pos = self.pos;
        let mut acc: Option<Frag> = None;
        let reparse = |p: &mut Self| -> Result<Frag, String> {
            if p.insts.len() >= prpl_constants::REGEX_STATES {
                return Err(prpl_diag::error_text!(regex_limit).to_owned());
            }
            p.pos = atom_start;
            let f = p.parse_atom()?;
            debug_assert!(p.pos <= atom_end);
            Ok(f)
        };
        for _ in 0..min_n {
            let f = reparse(self)?;
            acc = Some(match acc {
                None => f,
                Some(prev) => {
                    self.patch(&prev.outs, f.start);
                    Frag {
                        start: prev.start,
                        outs: f.outs,
                    }
                }
            });
        }
        if let Some(max_n) = max_opt {
            for _ in min_n..max_n {
                let f = reparse(self)?;
                let sp = self.push(Inst::Split(f.start, usize::MAX));
                let mut outs = f.outs;
                outs.push((sp, true));
                let opt = Frag { start: sp, outs };
                acc = Some(match acc {
                    None => opt,
                    Some(prev) => {
                        self.patch(&prev.outs, opt.start);
                        Frag {
                            start: prev.start,
                            outs: opt.outs,
                        }
                    }
                });
            }
        } else {
            let f = reparse(self)?;
            let sp = self.push(Inst::Split(f.start, usize::MAX));
            self.patch(&f.outs, sp);
            let star = Frag {
                start: sp,
                outs: vec![(sp, true)],
            };
            acc = Some(match acc {
                None => star,
                Some(prev) => {
                    self.patch(&prev.outs, star.start);
                    Frag {
                        start: prev.start,
                        outs: star.outs,
                    }
                }
            });
        }
        self.pos = saved_pos;
        Ok(acc.unwrap_or_else(|| {
            let sp = self.push(Inst::Split(usize::MAX, usize::MAX));
            Frag {
                start: sp,
                outs: vec![(sp, false), (sp, true)],
            }
        }))
    }

    fn parse_atom(&mut self) -> Result<Frag, String> {
        let b = *self
            .bytes
            .get(self.pos)
            .ok_or(prpl_diag::error_text!(regex_end))?;
        self.pos += 1;
        match b {
            b'(' => {
                if self.depth >= prpl_constants::REGEX_DEPTH {
                    return Err(prpl_diag::error_text!(regex_limit).to_owned());
                }
                self.depth += 1;
                let inner = self.parse_alt()?;
                self.depth -= 1;
                if self.bytes.get(self.pos) != Some(&b')') {
                    return Err(prpl_diag::error_text!(regex_open_group).to_owned());
                }
                self.pos += 1;
                Ok(inner)
            }
            b'[' => self.parse_class(),
            b'.' => {
                let id = self.push(Inst::Any(usize::MAX));
                Ok(Frag {
                    start: id,
                    outs: vec![(id, false)],
                })
            }
            b'^' => {
                let id = self.push(Inst::AnchorStart(usize::MAX));
                Ok(Frag {
                    start: id,
                    outs: vec![(id, false)],
                })
            }
            b'$' => {
                let id = self.push(Inst::AnchorEnd(usize::MAX));
                Ok(Frag {
                    start: id,
                    outs: vec![(id, false)],
                })
            }
            b'\\' => self.parse_escape(),
            other => {
                let id = self.push(Inst::Byte(other, usize::MAX));
                Ok(Frag {
                    start: id,
                    outs: vec![(id, false)],
                })
            }
        }
    }

    fn parse_escape(&mut self) -> Result<Frag, String> {
        let esc = *self
            .bytes
            .get(self.pos)
            .ok_or(prpl_diag::error_text!(regex_backslash))?;
        self.pos += 1;
        if let Some((negated, bits)) = builtin_class_bits(esc) {
            let id = self.push(Inst::Class {
                negated,
                bits,
                next: usize::MAX,
            });
            return Ok(Frag {
                start: id,
                outs: vec![(id, false)],
            });
        }
        let lit = match esc {
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            other => other,
        };
        let id = self.push(Inst::Byte(lit, usize::MAX));
        Ok(Frag {
            start: id,
            outs: vec![(id, false)],
        })
    }

    fn parse_class(&mut self) -> Result<Frag, String> {
        let mut negated = false;
        if self.bytes.get(self.pos) == Some(&b'^') {
            negated = true;
            self.pos += 1;
        }
        let mut bits = [0u64; 4];
        let mut first = true;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b == b']' && !first {
                self.pos += 1;
                let id = self.push(Inst::Class {
                    negated,
                    bits,
                    next: usize::MAX,
                });
                return Ok(Frag {
                    start: id,
                    outs: vec![(id, false)],
                });
            }
            first = false;
            self.pos += 1;
            let ch = if b == b'\\' {
                let next_b = *self
                    .bytes
                    .get(self.pos)
                    .ok_or(prpl_diag::error_text!(regex_class_escape))?;
                self.pos += 1;
                if let Some((false, cls)) = builtin_class_bits(next_b) {
                    for i in 0..4 {
                        bits[i] |= cls[i];
                    }
                    continue;
                }
                next_b
            } else {
                b
            };
            if self.bytes.get(self.pos) == Some(&b'-')
                && self.bytes.get(self.pos + 1).is_some_and(|&x| x != b']')
            {
                let hi = self.bytes[self.pos + 1];
                self.pos += 2;
                for c in ch..=hi {
                    bit_set(&mut bits, c);
                }
            } else {
                bit_set(&mut bits, ch);
            }
        }
        Err(prpl_diag::error_text!(regex_open_class).to_owned())
    }
}

fn builtin_class_bits(esc: u8) -> Option<(bool, [u64; 4])> {
    let mut bits = [0u64; 4];
    let (kind, neg) = match esc {
        b'd' => (0, false),
        b'D' => (0, true),
        b'w' => (1, false),
        b'W' => (1, true),
        b's' => (2, false),
        b'S' => (2, true),
        _ => return None,
    };
    for c in 0u8..=127u8 {
        let ok = match kind {
            0 => c.is_ascii_digit(),
            1 => c.is_ascii_alphanumeric() || c == b'_',
            _ => matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C),
        };
        if ok {
            bit_set(&mut bits, c);
        }
    }
    Some((neg, bits))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_repeats_reject_excess_work_without_truncating_valid_patterns() {
        for pattern in [
            "x{9999999999999999999999999999999999}",
            "(x{100}){100}",
            "x{999999,}",
        ] {
            assert!(Regex::compile(pattern, false).is_err());
        }
        let re = Regex::compile("^[a-z]{65,256}$", false).unwrap();
        for n in [64, 65, 256, 257] {
            assert_eq!(re.is_match(&"a".repeat(n)), (65..=256).contains(&n));
        }
    }

    #[test]
    fn matches_patterns_and_resists_redos_in_linear_time() {
        let re = Regex::compile("(ERROR|WARN).*timeout=[0-9]+", false).unwrap();
        assert!(re.is_match("2026 WARN db timeout=420ms"));
        assert!(!re.is_match("2026 INFO ok"));

        // Classic catastrophic backtracking ReDoS pattern completes instantly in O(N*M).
        let evil = Regex::compile("(a+)+b", false).unwrap();
        let input = format!("{}c", "a".repeat(50));
        assert!(!evil.is_match(&input));

        let evil2 = Regex::compile(
            "a?a?a?a?a?a?a?a?a?a?a?a?a?a?a?a?a?a?a?a?aaaaaaaaaaaaaaaaaaaa",
            false,
        )
        .unwrap();
        assert!(evil2.is_match(&"a".repeat(20)));
    }
}
