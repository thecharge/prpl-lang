//! Search one or more expressions without splitting a UTF-8 scalar.
use super::{Machine, Regex};
use prpl_constants::regex::{WORD, flags};
use std::ops::Range;

pub(super) struct Scope<'a> {
    pub(super) text: &'a str,
    word: bool,
    line: bool,
}

impl Scope<'_> {
    pub(super) fn starts(&self, pos: usize) -> bool {
        pos == 0 || (!self.line && (!self.word || flags(self.text.as_bytes()[pos - 1]) & WORD == 0))
    }

    pub(super) fn ends(&self, pos: usize) -> bool {
        pos == self.text.len()
            || (!self.line && (!self.word || flags(self.text.as_bytes()[pos]) & WORD == 0))
    }

    fn step(&self, pos: usize) -> usize {
        pos + self.text[pos..].chars().next().map_or(1, char::len_utf8)
    }

    fn fixed(&self, mut pos: usize, needle: &str, fold: bool) -> Option<Range<usize>> {
        while let Some(tail) = self.text.get(pos..) {
            let offset = if fold && !needle.is_empty() {
                tail.as_bytes()
                    .windows(needle.len())
                    .position(|s| s.eq_ignore_ascii_case(needle.as_bytes()))?
            } else {
                tail.find(needle)?
            };
            let start = pos + offset;
            let end = start + needle.len();
            if self.starts(start) && self.ends(end) {
                return Some(start..end);
            }
            if self.line {
                return None;
            }
            pos = self.step(start);
        }
        None
    }
}

struct Pending<'a> {
    re: &'a Regex,
    machine: Machine,
    next: Option<Range<usize>>,
    exhausted: bool,
}

impl Pending<'_> {
    fn candidate(&mut self, scope: &Scope<'_>, pos: usize) -> Option<Range<usize>> {
        if self.exhausted {
            return None;
        }
        if self.next.as_ref().is_none_or(|span| span.start < pos) {
            self.next = if let Some(lit) = &self.re.literal {
                scope.fixed(pos, lit, self.re.fold_literal)
            } else {
                self.machine.find(self.re, scope, pos)
            };
            self.exhausted = self.next.is_none();
        }
        self.next.clone()
    }
}

impl Regex {
    /// Treat metacharacters as literal bytes. Fixed file searches with
    /// case disabled compare ASCII letters without locale conversions.
    #[must_use]
    pub fn fixed(pattern: &str, ignore_ascii_case: bool) -> Self {
        Self {
            insts: vec![],
            start: 0,
            literal: Some(pattern.to_owned()),
            fold_literal: ignore_ascii_case,
        }
    }

    /// Leftmost, longest, non-overlapping byte ranges in the original UTF-8.
    pub fn spans<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        Self::spans_in(std::slice::from_ref(self), text, false, false)
    }

    /// An alternative may overlap a match from another pattern. Preserve
    /// later candidates, and restart an overlapping pattern at the new cursor.
    pub fn spans_in<'a>(
        patterns: &'a [Self],
        text: &'a str,
        word: bool,
        line: bool,
    ) -> impl Iterator<Item = Range<usize>> + 'a {
        let scope = Scope { text, word, line };
        let mut states: Vec<_> = patterns
            .iter()
            .map(|re| Pending {
                re,
                machine: Machine::new(re.insts.len()),
                next: None,
                exhausted: false,
            })
            .collect();
        let mut pos = 0;
        std::iter::from_fn(move || {
            if pos > text.len() || line && pos > 0 {
                return None;
            }
            let best = states
                .iter_mut()
                .filter_map(|s| s.candidate(&scope, pos))
                .min_by_key(|r| (r.start, std::cmp::Reverse(r.end)))?;
            pos = if best.is_empty() {
                scope.step(best.end)
            } else {
                best.end
            };
            Some(best)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Regex;

    #[test]
    fn leftmost_longest_spans_use_byte_offsets_and_scalar_progress() {
        let text = "aéé🤖z";
        let ranges = |pat: &str| {
            Regex::compile(pat, false)
                .unwrap()
                .spans(text)
                .collect::<Vec<_>>()
        };
        assert_eq!(ranges("é+|🤖"), [1..5, 5..9]);
        assert_eq!(ranges("."), [0..1, 1..3, 3..5, 5..9, 9..10]);
        assert_eq!(ranges(""), [0..0, 1..1, 3..3, 5..5, 9..9, 10..10]);
        assert_eq!(ranges("b*"), ranges(""));
    }

    #[test]
    fn constraints_apply_before_choosing_the_longest_span() {
        let patterns = [Regex::compile("word|word-?", false).unwrap()];
        let text = "sword word-next word- ";
        assert_eq!(
            Regex::spans_in(&patterns, text, true, false).collect::<Vec<_>>(),
            [6..10, 16..21]
        );
        assert!(
            Regex::spans_in(&patterns, text, false, true)
                .next()
                .is_none()
        );
    }
}
