//! Bounded Thompson regex machine for the VM, checker and browser IDE.
//! State sets retain the earliest start at each instruction. Positions
//! are byte offsets, and transitions consume exactly one Unicode scalar.
mod atoms;
mod parser;
mod spans;

use atoms::{Atom, boundary};
use prpl_constants::regex::{META, flags};

#[derive(Debug, Clone)]
enum Inst {
    Consume(Atom, bool, usize),
    AnchorStart(usize),
    AnchorEnd(usize),
    Boundary(bool, usize),
    Split(usize, usize),
    Match,
}

impl Inst {
    fn transition(&self, c: char) -> Option<usize> {
        match self {
            Self::Consume(atom, fold, target) if atom.matches(c, *fold) => Some(*target),
            _ => None,
        }
    }
}

/// A compiled pattern with an optional literal fast path.
#[derive(Debug, Clone)]
pub struct Regex {
    insts: Vec<Inst>,
    start: usize,
    literal: Option<String>,
    fold_literal: bool,
}

impl Regex {
    /// Compile a pattern with an optional initial case flag.
    pub fn compile(pattern: &str, ignore_case: bool) -> Result<Self, String> {
        if !ignore_case && !pattern.bytes().any(|b| flags(b) & META != 0) {
            return Ok(Self::fixed(pattern, false));
        }
        let (insts, start) = parser::compile(pattern, ignore_case)?;
        Ok(Self {
            insts,
            start,
            literal: None,
            fold_literal: false,
        })
    }

    /// Check for a match without materializing the substrings.
    pub fn is_match(&self, haystack: &str) -> bool {
        if let Some(lit) = &self.literal {
            if self.fold_literal {
                return self.spans(haystack).next().is_some();
            }
            return haystack.contains(lit);
        }
        self.is_match_lazy_dfa(haystack.as_bytes())
            .unwrap_or_else(|| self.spans(haystack).next().is_some())
    }

    /// Return all matched slices.
    pub fn find_all<'a>(&self, text: &'a str) -> Vec<&'a str> {
        self.spans(text).map(|range| &text[range]).collect()
    }

    /// Replace each match, keeping the full scalar after a zero-width match.
    pub fn replace_all(&self, text: &str, replacement: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for span in self.spans(text) {
            out.push_str(&text[last..span.start]);
            out.push_str(replacement);
            last = span.end;
        }
        out.push_str(&text[last..]);
        out
    }

    /// Return the unmatched slices including any empty parts.
    pub fn split<'a>(&self, text: &'a str) -> Vec<&'a str> {
        let mut parts = Vec::new();
        let mut last = 0;
        for span in self.spans(text) {
            parts.push(&text[last..span.start]);
            last = span.end;
        }
        parts.push(&text[last..]);
        parts
    }

    fn is_match_lazy_dfa(&self, hay: &[u8]) -> Option<bool> {
        const CACHE_SIZE: usize = 512;
        if !hay.is_ascii()
            || self.insts.len() > 64
            || self.insts.iter().any(|i| {
                matches!(
                    i,
                    Inst::AnchorStart(_) | Inst::AnchorEnd(_) | Inst::Boundary(..)
                )
            })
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
            if let Some(target) = self.insts[idx].transition(char::from(byte)) {
                next |= 1u64 << target;
            }
        }
        self.epsilon_mask(next)
    }
}

#[derive(Default)]
struct Machine {
    current: Vec<(usize, usize)>,
    next: Vec<(usize, usize)>,
    seen: Vec<bool>,
    stack: Vec<usize>,
}

impl Machine {
    fn new(states: usize) -> Self {
        Self {
            seen: vec![false; states],
            ..Self::default()
        }
    }

    fn find(
        &mut self,
        re: &Regex,
        scope: &spans::Scope<'_>,
        from: usize,
    ) -> Option<std::ops::Range<usize>> {
        let text = scope.text;
        self.current.clear();
        self.seen.fill(false);
        let mut best: Option<std::ops::Range<usize>> = None;
        let mut pos = from;
        loop {
            if best.is_none() && scope.starts(pos) {
                self.add(re, re.start, pos, text.as_bytes(), pos);
            }
            if scope.ends(pos)
                && let Some(&(_, start)) = self
                    .current
                    .iter()
                    .find(|&&(pc, _)| matches!(re.insts[pc], Inst::Match))
            {
                best = Some(start..pos);
            }
            let Some(c) = text[pos..].chars().next() else {
                break;
            };
            pos += c.len_utf8();
            std::mem::swap(&mut self.current, &mut self.next);
            self.current.clear();
            self.seen.fill(false);
            for i in 0..self.next.len() {
                let (pc, start) = self.next[i];
                if best.as_ref().is_some_and(|span| start > span.start) {
                    break;
                }
                if let Some(target) = re.insts[pc].transition(c) {
                    self.add(re, target, start, text.as_bytes(), pos);
                }
            }
            if best.is_some() && self.current.is_empty() {
                break;
            }
        }
        best
    }

    // Threads enter in nondecreasing start order. A later thread that
    // reaches the same instruction cannot improve a leftmost match.
    fn add(&mut self, re: &Regex, pc: usize, start: usize, hay: &[u8], pos: usize) {
        self.stack.push(pc);
        while let Some(s) = self.stack.pop() {
            if std::mem::replace(&mut self.seen[s], true) {
                continue;
            }
            match re.insts[s] {
                Inst::Split(a, b) => {
                    self.stack.push(b);
                    self.stack.push(a);
                }
                Inst::AnchorStart(target) if pos == 0 || hay[pos - 1] == b'\n' => {
                    self.stack.push(target);
                }
                Inst::AnchorEnd(target) if pos == hay.len() || hay[pos] == b'\n' => {
                    self.stack.push(target);
                }
                Inst::Boundary(want, target) if boundary(hay, pos) == want => {
                    self.stack.push(target);
                }
                Inst::Consume(..) | Inst::Match => self.current.push((s, start)),
                _ => {}
            }
        }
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
