//! Built-in offline spell checker for PRPL code, `///` doc comments, identifiers,
//! and Markdown documentation (`W010`, zero external CI required).

mod dict;

use prpl_diag::Diagnostic;
use prpl_syntax::{SyntaxKind, lex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Scope toggles selecting which PRPL syntax regions are spell-checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellScope {
    /// Check `//` comments (default `true`).
    #[serde(default = "default_true")]
    pub check_comments: bool,
    /// Check `///` doc comments (default `true`).
    #[serde(default = "default_true")]
    pub check_docs: bool,
    /// Check identifier word segments (default `true`).
    #[serde(default = "default_true")]
    pub check_identifiers: bool,
}

impl Default for SpellScope {
    fn default() -> Self {
        Self {
            check_comments: true,
            check_docs: true,
            check_identifiers: true,
        }
    }
}

/// Project-level `[spell]` configuration loaded from `pkg.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellConfig {
    /// Enable spell checking (default `true`).
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Which syntax regions to inspect.
    #[serde(flatten)]
    pub scope: SpellScope,
    /// Additional accepted domain words (allow-list, case-insensitive).
    #[serde(default)]
    pub extra_words: Vec<String>,
    /// Explicitly denied words flagged even if present in the built-in dictionary (deny-list).
    #[serde(default)]
    pub forbidden_words: Vec<String>,
    /// Optional path to a newline-delimited project dictionary word list file.
    #[serde(default)]
    pub dictionary_file: Option<String>,
    /// Words explicitly ignored in this project (case-insensitive).
    #[serde(default)]
    pub ignore: Vec<String>,
    /// Maximum directory recursion depth (0 = unlimited).
    #[serde(default = "default_max_depth")]
    pub max_depth: usize,
    /// Relative path prefixes or glob patterns excluded from spell checking.
    #[serde(default = "default_exclude_paths")]
    pub exclude_paths: Vec<String>,
}

const fn default_true() -> bool {
    true
}

fn default_max_depth() -> usize {
    prpl_config::SpellDefaultsConfig::default().max_depth
}

fn default_exclude_paths() -> Vec<String> {
    prpl_constants::DEFAULT_SKIP_DIRS
        .iter()
        .map(|d| format!("{d}/"))
        .collect()
}

impl Default for SpellConfig {
    fn default() -> Self {
        let d = prpl_config::SpellDefaultsConfig::default();
        Self {
            enabled: d.enabled,
            scope: SpellScope::default(),
            extra_words: d.extra_words,
            forbidden_words: d.forbidden_words,
            dictionary_file: None,
            ignore: Vec::new(),
            max_depth: d.max_depth,
            exclude_paths: default_exclude_paths(),
        }
    }
}

impl SpellConfig {
    /// Load additional words from `dictionary_file` relative to `base_dir` (one word per line; `#` comments ignored).
    pub fn load_dictionary_file(&mut self, base_dir: &std::path::Path) {
        let Some(rel) = self.dictionary_file.as_deref() else {
            return;
        };
        let path = base_dir.join(rel);
        let Ok(raw) = std::fs::read_to_string(path) else {
            return;
        };
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            self.extra_words.push(trimmed.to_owned());
        }
    }

    /// True when `rel_path` matches any configured `exclude_paths` prefix or wildcard pattern.
    pub fn is_path_excluded(&self, rel_path: &str) -> bool {
        let norm = rel_path.replace('\\', "/");
        self.exclude_paths.iter().any(|pat| {
            let p = pat.trim().trim_start_matches("./");
            if p.is_empty() {
                return false;
            }
            if let Some(ext) = p.strip_prefix("*.") {
                norm.ends_with(&format!(".{ext}"))
            } else if p.ends_with('/') {
                norm.starts_with(p) || norm.contains(&format!("/{p}"))
            } else {
                norm == p || norm.starts_with(&format!("{p}/")) || norm.contains(&format!("/{p}/"))
            }
        })
    }
}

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
        Diagnostic::warning(
            "W010",
            &self.file,
            self.line,
            format!("possible spelling error '{}' in {}", self.word, self.kind),
            format!(
                "Word '{}' at line {} column {} looks misspelled.",
                self.word, self.line, self.column
            ),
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
        let mut words: BTreeSet<String> =
            dict::CORE_WORDS.iter().map(|w| (*w).to_owned()).collect();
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
        let known_typos = dict::COMMON_TYPOS
            .iter()
            .filter(|(bad, _)| !words.contains(*bad))
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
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
        let (tokens, _) = lex(src, file);
        for tok in tokens {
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
        let mut edits: Vec<(usize, usize, String)> = issues
            .iter()
            .filter_map(|i| {
                let first = i.suggestions.first()?;
                if first.contains(' ') && i.kind == "identifier" {
                    return None;
                }
                Some((i.start, i.end, match_case(&i.word, first)))
            })
            .collect();
        edits.sort_by_key(|e| e.0);
        edits.dedup_by_key(|e| e.0);

        let mut out = String::with_capacity(src.len());
        let mut cursor = 0usize;
        let mut count = 0usize;
        for (start, end, repl) in edits {
            if start < cursor || end > src.len() {
                continue;
            }
            out.push_str(&src[cursor..start]);
            out.push_str(&repl);
            cursor = end;
            count += 1;
        }
        out.push_str(&src[cursor..]);
        (out, count)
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
        if word.len() < 3 || word.bytes().all(|b| b.is_ascii_uppercase()) {
            return None;
        }
        let low = word.to_ascii_lowercase();
        if self.forbidden.contains(&low) {
            return Some(Vec::new());
        }
        if self.is_known_word(&low) {
            return None;
        }
        if let Some(fix) = self.known_typos.get(&low) {
            return Some(vec![fix.clone()]);
        }
        let max_dist = if low.len() >= 7 { 2 } else { 1 };
        let mut best: Vec<(usize, &str)> = Vec::new();
        for cand in &self.words {
            if cand.len().abs_diff(low.len()) > max_dist {
                continue;
            }
            let d = damerau_levenshtein(&low, cand);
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

    #[test]
    fn respects_exclude_paths_inline_ignores_and_dictionary_file() {
        let mut cfg = SpellConfig {
            exclude_paths: vec!["generated/".to_owned(), "*.gen.prpl".to_owned()],
            ..SpellConfig::default()
        };
        let tmp = std::env::temp_dir().join("prpl_spell_dict_test");
        let _ = std::fs::create_dir_all(&tmp);
        std::fs::write(tmp.join("project.dict"), "# custom words\nkubernetsx\n").unwrap();
        cfg.dictionary_file = Some("project.dict".to_owned());
        cfg.load_dictionary_file(&tmp);
        let _ = std::fs::remove_dir_all(&tmp);

        let checker = SpellChecker::new(cfg);
        assert!(
            checker
                .check_prpl("generated/api.prpl", "// teh broken")
                .is_empty()
        );
        assert!(
            checker
                .check_prpl("src/types.gen.prpl", "// teh broken")
                .is_empty()
        );
        let inline = "// prpl-spell:ignore teh\n// teh kubernetsx works\n";
        assert!(checker.check_prpl("src/main.prpl", inline).is_empty());
    }
}
