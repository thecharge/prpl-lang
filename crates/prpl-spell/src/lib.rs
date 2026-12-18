//! Built-in offline spell checker for PRPL code, `///` doc comments, identifiers,
//! and Markdown documentation (`W010`, zero external CI required).

mod bindings;
pub use bindings::ModuleBindings;
mod dict;
mod fixes;
pub use fixes::editor_corrections;

use prpl_diag::Diagnostic;
use prpl_syntax::SyntaxKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use prpl_config::spell::{SpellConfig, SpellScope};

/// One detected spelling issue with exact byte range and suggested replacements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellIssue {
    /// File path or logical document name.
    pub file: String,
    /// 1-based line number.
    pub line: usize,
    /// 1-based column number.
    pub column: usize,
    /// Start byte offset in source text.
    pub start: usize,
    /// Exclusive end byte offset in source text.
    pub end: usize,
    /// Exact misspelled word slice.
    pub word: String,
    /// Context category (`"doc"`, `"comment"`, `"identifier"`, or `"markdown"`).
    pub kind: String,
    /// Ranked replacement suggestions (best first).
    pub suggestions: Vec<String>,
}

impl SpellIssue {
    /// Convert this issue into a standard PRPL `W010` diagnostic.
    pub fn to_diagnostic(&self) -> Diagnostic {
        let fix = self.suggestions.first().map_or_else(
            || "Add this term to [spell] extra_words in pkg.toml if intentional.".to_owned(),
            |s| format!("Replace '{}' with '{}'.", self.word, s),
        );
        prpl_diag::spelling::misspelled_word(
            &self.file,
            self.line,
            &self.word,
            &self.kind,
            self.line,
            self.column,
            fix,
        )
    }
}

/// Offline dictionary and checker instance.
pub struct SpellChecker {
    words: BTreeSet<String>,
    forbidden: BTreeSet<String>,
    known_typos: BTreeMap<String, String>,
    cfg: SpellConfig,
}

impl SpellChecker {
    /// Build a spell checker with the built-in vocabulary plus `cfg` overrides.
    pub fn new(cfg: SpellConfig) -> Self {
        let mut words: BTreeSet<String> = dict::words().map(str::to_owned).collect();
        for w in &cfg.extra_words {
            let low = w.trim().to_ascii_lowercase();
            if !low.is_empty() {
                words.insert(low);
            }
        }
        for w in &cfg.ignore {
            let low = w.trim().to_ascii_lowercase();
            if !low.is_empty() {
                words.insert(low);
            }
        }
        let mut forbidden = BTreeSet::new();
        for w in &cfg.forbidden_words {
            let low = w.trim().to_ascii_lowercase();
            if !low.is_empty() {
                words.remove(&low);
                forbidden.insert(low);
            }
        }
        let known_typos = dict::corrections()
            .filter(|(bad, _)| !words.contains(*bad))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        Self {
            words,
            forbidden,
            known_typos,
            cfg,
        }
    }

    /// Check a PRPL `.prpl` source file across comments, `///` docs, and identifiers.
    pub fn check_prpl(&self, file: &str, src: &str) -> Vec<SpellIssue> {
        if !self.cfg.enabled || self.cfg.is_path_excluded(file) {
            return Vec::new();
        }
        let inline_ignores = collect_inline_ignores(src);
        let mut issues = Vec::new();
        for tok in fixes::source_tokens(src, file) {
            let start = tok.span.start;
            let text = tok.text.as_str();
            match tok.kind {
                SyntaxKind::DocComment if self.cfg.scope.check_docs => {
                    self.scan_prose_slice(file, src, start, text, "doc", &mut issues);
                }
                SyntaxKind::Comment if self.cfg.scope.check_comments => {
                    if !text.contains("prpl-spell:ignore") {
                        self.scan_prose_slice(file, src, start, text, "comment", &mut issues);
                    }
                }
                SyntaxKind::Ident if self.cfg.scope.check_identifiers => {
                    self.scan_identifier(file, src, start, text, &mut issues);
                }
                _ => {}
            }
        }
        issues.retain(|i| !inline_ignores.contains(&i.word.to_ascii_lowercase()));
        issues
    }

    /// Check a Markdown document, skipping fenced code blocks, inline code, and URLs.
    pub fn check_markdown(&self, file: &str, src: &str) -> Vec<SpellIssue> {
        if !self.cfg.enabled || self.cfg.is_path_excluded(file) {
            return Vec::new();
        }
        let inline_ignores = collect_inline_ignores(src);
        let mut issues = Vec::new();
        let mut in_fence = false;
        let mut offset = 0usize;
        for raw_line in src.split_inclusive('\n') {
            let trimmed = raw_line.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                in_fence = !in_fence;
                offset += raw_line.len();
                continue;
            }
            if !in_fence && !raw_line.contains("prpl-spell:ignore") {
                self.scan_prose_slice(file, src, offset, raw_line, "markdown", &mut issues);
            }
            offset += raw_line.len();
        }
        issues.retain(|i| !inline_ignores.contains(&i.word.to_ascii_lowercase()));
        issues
    }

    /// Apply unambiguous single-suggestion spelling fixes to `src`, returning `(fixed, count)`.
    pub fn apply_fixes(&self, src: &str, issues: &[SpellIssue]) -> (String, usize) {
        self.checked_fixes(src, issues)
            .unwrap_or_else(|_| (src.to_owned(), 0))
    }

    fn scan_prose_slice(
        &self,
        file: &str,
        full_src: &str,
        base_offset: usize,
        slice: &str,
        kind: &str,
        issues: &mut Vec<SpellIssue>,
    ) {
        let bytes = slice.as_bytes();
        let mut i = 0usize;
        let mut in_backtick = false;
        while i < bytes.len() {
            if bytes[i] == b'`' {
                in_backtick = !in_backtick;
                i += 1;
                continue;
            }
            if in_backtick {
                i += 1;
                continue;
            }
            if bytes[i..].starts_with(b"http://")
                || bytes[i..].starts_with(b"https://")
                || bytes[i..].starts_with(b"file://")
            {
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b')' {
                    i += 1;
                }
                continue;
            }
            if !bytes[i].is_ascii_alphabetic() {
                i += 1;
                continue;
            }
            let w_start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            let word = &slice[w_start..i];
            if let Some(suggestions) = self.check_word(word) {
                let abs_start = base_offset + w_start;
                let (line, column) = line_col(full_src, abs_start);
                issues.push(SpellIssue {
                    file: file.to_owned(),
                    line,
                    column,
                    start: abs_start,
                    end: base_offset + i,
                    word: word.to_owned(),
                    kind: kind.to_owned(),
                    suggestions,
                });
            }
        }
    }

    fn scan_identifier(
        &self,
        file: &str,
        full_src: &str,
        base_offset: usize,
        ident: &str,
        issues: &mut Vec<SpellIssue>,
    ) {
        for (seg_start, seg_end, seg) in split_identifier_segments(ident) {
            if let Some(suggestions) = self.check_word(seg) {
                let abs_start = base_offset + seg_start;
                let (line, column) = line_col(full_src, abs_start);
                issues.push(SpellIssue {
                    file: file.to_owned(),
                    line,
                    column,
                    start: abs_start,
                    end: base_offset + seg_end,
                    word: seg.to_owned(),
                    kind: "identifier".to_owned(),
                    suggestions,
                });
            }
        }
    }

    /// Return `Some(suggestions)` if `word` looks misspelled, or `None` if accepted.
    pub fn check_word(&self, word: &str) -> Option<Vec<String>> {
        let low = word.to_ascii_lowercase();
        if self.forbidden.contains(&low) {
            return Some(Vec::new());
        }
        if word.len() < 3
            || word.bytes().all(|b| b.is_ascii_uppercase())
            || self.is_known_word(&low)
        {
            return None;
        }
        if let Some(fix) = self.known_typos.get(&low) {
            return Some(vec![fix.clone()]);
        }
        self.nearest_suggestions(&low)
    }

    fn nearest_suggestions(&self, low: &str) -> Option<Vec<String>> {
        let max_dist = if low.len() >= 7 { 2 } else { 1 };
        let mut best: Vec<(usize, &str)> = Vec::new();
        for cand in &self.words {
            if cand.len().abs_diff(low.len()) > max_dist {
                continue;
            }
            let d = damerau_levenshtein(low, cand);
            if d > 0 && d <= max_dist {
                best.push((d, cand.as_str()));
            }
        }
        best.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(b.1)));
        let min_d = best.first()?.0;
        // Require high confidence: distance-1 edit, or unique distance-2 for longer words.
        if min_d == 1 || (min_d == 2 && low.len() >= 7 && best.len() <= 2) {
            let out: Vec<String> = best
                .into_iter()
                .filter(|(d, _)| *d == min_d)
                .take(3)
                .map(|(_, s)| s.to_owned())
                .collect();
            return (!out.is_empty()).then_some(out);
        }
        None
    }

    fn is_known_word(&self, low: &str) -> bool {
        if self.words.contains(low) {
            return true;
        }
        if self.has_known_stem(low) {
            return true;
        }
        for prefix in [
            "un", "re", "pre", "non", "sub", "mis", "dis", "over", "under", "auto", "multi",
            "anti", "inter", "self", "co", "de",
        ] {
            if let Some(rest) = low.strip_prefix(prefix)
                && rest.len() >= 3
                && (self.words.contains(rest) || self.has_known_stem(rest))
            {
                return true;
            }
        }
        false
    }

    fn has_known_stem(&self, w: &str) -> bool {
        let suffixes = [
            "ies", "ied", "ing", "ers", "est", "ion", "ity", "ize", "ise", "ous", "ful", "ble",
            "ess", "ment", "ness", "able", "ible", "tion", "ally", "ed", "er", "es", "ly", "al",
            "ic", "s", "d",
        ];
        for suf in suffixes {
            let Some(stem) = w.strip_suffix(suf) else {
                continue;
            };
            if stem.len() < 3 {
                continue;
            }
            if self.words.contains(stem) {
                return true;
            }
            let with_e = format!("{stem}e");
            if self.words.contains(&with_e) {
                return true;
            }
            if suf == "ies" || suf == "ied" {
                let with_y = format!("{stem}y");
                if self.words.contains(&with_y) {
                    return true;
                }
            }
            // Doubled final consonant: e.g. running -> run, pinned -> pin
            let sb = stem.as_bytes();
            if sb.len() >= 4 && sb[sb.len() - 1] == sb[sb.len() - 2] {
                let undoubled = &stem[..stem.len() - 1];
                if self.words.contains(undoubled) {
                    return true;
                }
            }
        }
        false
    }
}

/// Split `snake_case`, `camelCase`, and `PascalCase` identifiers into `(start, end, slice)`.
pub fn split_identifier_segments(ident: &str) -> Vec<(usize, usize, &str)> {
    let bytes = ident.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if !bytes[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
            let prev_lower = bytes[i - 1].is_ascii_lowercase();
            let cur_upper = bytes[i].is_ascii_uppercase();
            let next_lower = i + 1 < bytes.len() && bytes[i + 1].is_ascii_lowercase();
            if cur_upper && (prev_lower || (bytes[i - 1].is_ascii_uppercase() && next_lower)) {
                break;
            }
            i += 1;
        }
        out.push((start, i, &ident[start..i]));
    }
    out
}

fn collect_inline_ignores(src: &str) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for line in src.lines() {
        if let Some((_, rest)) = line.split_once("prpl-spell:ignore") {
            for tok in rest.split(|c: char| !c.is_ascii_alphabetic()) {
                if tok.len() >= 2 {
                    set.insert(tok.to_ascii_lowercase());
                }
            }
        }
    }
    set
}

fn line_col(src: &str, byte_offset: usize) -> (usize, usize) {
    let prefix = &src[..byte_offset.min(src.len())];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = prefix
        .rfind('\n')
        .map_or(prefix.len() + 1, |p| prefix.len() - p);
    (line, col)
}

fn match_case(orig: &str, replacement: &str) -> String {
    if orig.bytes().all(|b| b.is_ascii_uppercase()) {
        replacement.to_ascii_uppercase()
    } else if orig.as_bytes().first().is_some_and(u8::is_ascii_uppercase) {
        let mut chars = replacement.chars();
        match chars.next() {
            Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
            None => String::new(),
        }
    } else {
        replacement.to_owned()
    }
}

fn damerau_levenshtein(a: &str, b: &str) -> usize {
    let a = a.as_bytes();
    let b = b.as_bytes();
    let n = a.len();
    let m = b.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in dp.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(dp[i - 2][j - 2] + 1);
            }
            dp[i][j] = best;
        }
    }
    dp[n][m]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_typos_in_prpl_docs_comments_and_identifiers() {
        let checker = SpellChecker::new(SpellConfig::default());
        let src = "/// Calcluate teh performace score.\n// Recieve user inpt.\nfn calcluate_total(user_inpt: int): int {\n    return user_inpt\n}\n";
        let issues = checker.check_prpl("demo.prpl", src);
        let words: Vec<&str> = issues.iter().map(|i| i.word.as_str()).collect();
        assert!(words.contains(&"Calcluate"), "got {words:?}");
        assert!(words.contains(&"teh"), "got {words:?}");
        assert!(words.contains(&"performace"), "got {words:?}");
        assert!(words.contains(&"Recieve"), "got {words:?}");
        assert!(words.contains(&"calcluate"), "got {words:?}");
        assert!(words.contains(&"inpt"), "got {words:?}");
    }

    #[test]
    fn applies_case_preserving_fixes_cleanly() {
        let checker = SpellChecker::new(SpellConfig::default());
        let src = "// Recieve teh documetation\nfn calcluate_score(): int { return 1 }\n";
        let issues = checker.check_prpl("fix.prpl", src);
        let (fixed, count) = checker.apply_fixes(src, &issues);
        assert!(count >= 4, "expected >=4 fixes, got {count}: {fixed}");
        assert_eq!(
            fixed,
            "// Receive the documentation\nfn calculate_score(): int { return 1 }\n"
        );
    }

    #[test]
    fn skips_markdown_code_fences_and_inline_code() {
        let checker = SpellChecker::new(SpellConfig::default());
        let md = "# Guide\n\nUse `calcluate_fn` in code.\n\n```prpl\n// teh ignore inside fence\n```\n\nThis documetation has teh typo.\n";
        let issues = checker.check_markdown("guide.md", md);
        let words: Vec<&str> = issues.iter().map(|i| i.word.as_str()).collect();
        assert_eq!(words, vec!["documetation", "teh"]);
    }

    #[test]
    fn respects_extra_words_and_ignore_config() {
        let cfg = SpellConfig {
            extra_words: vec!["prplx".to_owned()],
            ignore: vec!["teh".to_owned()],
            ..SpellConfig::default()
        };
        let checker = SpellChecker::new(cfg);
        let issues = checker.check_prpl("ok.prpl", "// teh prplx module works cleanly\n");
        assert!(issues.is_empty(), "expected no issues, got {issues:?}");
    }
}

#[test]
fn dictionary_suggests_only_close_lowercase_words() {
    let checker = SpellChecker::new(SpellConfig {
        extra_words: vec!["quartzite".to_owned()],
        ..SpellConfig::default()
    });
    assert_eq!(checker.check_word("QUARTZIT"), None);
    assert_eq!(checker.check_word("quartzite"), None);
    assert_eq!(
        checker.check_word("quartzit"),
        Some(vec!["quartzite".to_owned()])
    );
    assert_eq!(checker.check_word("zzzzzzzzzzzzz"), None);
}

#[test]
fn suggestions_allow_two_edits_only_for_longer_words() {
    let mut checker = SpellChecker::new(SpellConfig::default());
    checker.words = BTreeSet::from(["example".into(), "exam".into()]);
    assert_eq!(
        checker.nearest_suggestions("ezamplz"),
        Some(vec!["example".to_owned()])
    );
    assert_eq!(checker.nearest_suggestions("ezaz"), None);
}
