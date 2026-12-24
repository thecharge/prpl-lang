//! Predicates on scalar values. Only the syntax and the ASCII fast path use bytes.
use prpl_constants::regex::{case_pair, flags};

#[derive(Debug, Clone)]
pub(super) enum Atom {
    Literal(char),
    Dot,
    Set(Class),
}

impl Atom {
    pub(super) fn matches(&self, c: char, fold: bool) -> bool {
        match self {
            Self::Literal(want) => *want == c || fold && case_pair(*want).0 == case_pair(c).0,
            Self::Dot => c != '\n',
            Self::Set(class) => class.matches(c, fold),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Class {
    pub(super) negated: bool,
    ascii: u128,
    wide: Vec<(char, char)>,
    include: u8,
    exclude: u8,
}

impl Class {
    pub(super) fn insert(&mut self, lo: char, hi: char) {
        if lo.is_ascii() {
            let top = u32::from(hi).min(127);
            self.ascii |= (u128::MAX >> (127 - top)) & (u128::MAX << u32::from(lo));
        }
        if !hi.is_ascii() {
            self.wide.push((lo, hi));
        }
    }

    pub(super) fn include(&mut self, mask: u8, complement: bool) {
        if complement {
            self.exclude |= mask;
        } else {
            self.include |= mask;
        }
    }

    fn matches(&self, c: char, fold: bool) -> bool {
        let mask = if c.is_ascii() { flags(c as u8) } else { 0 };
        let found = mask & self.include != 0
            || !mask & self.exclude != 0
            || self.contains(c)
            || fold && self.folded(c);
        found != self.negated
    }

    fn folded(&self, c: char) -> bool {
        let key = case_pair(c).0;
        self.contains(key)
            || self.contains(case_pair(key).1)
            || !self.wide.is_empty()
                && prpl_constants::regex::ALTERNATES
                    .iter()
                    .take_while(|&&(lower, _)| lower <= key)
                    .any(|&(lower, alias)| lower == key && self.contains(alias))
    }

    fn contains(&self, c: char) -> bool {
        if c.is_ascii() {
            return self.ascii & (1u128 << u32::from(c)) != 0;
        }
        self.wide.iter().any(|&(lo, hi)| lo <= c && c <= hi)
    }
}

pub(super) fn boundary(hay: &[u8], pos: usize) -> bool {
    let word = |index| {
        hay.get(index)
            .is_some_and(|&c| flags(c) & prpl_constants::regex::WORD != 0)
    };
    word(pos.wrapping_sub(1)) != word(pos)
}
