//! Normative diagnostic catalog (`E001`–`E054`, `W001`–`W004`, `F001`–`F011`),
//! Simplified Technical English formatter (`S-DIA-1`), JSON contract (`S-TOOL-2`),
//! and automated patch application (`prpl fix`).

#[macro_use]
mod templates;

pub mod budget;
pub mod checking;
mod cli;
pub mod cluster;
pub mod code;
pub mod compliance;
pub mod contracts;
pub mod dependencies;
pub mod documentation;
pub mod driver;
mod errors;
pub mod expansion;
pub mod expressions;
pub mod imports;
pub mod licenses;
pub mod lockfile;
pub mod manifest;
pub mod modules;
pub mod native;
pub mod package_memory;
pub mod range;
pub mod resolution;
pub mod runtime;
pub mod security;
pub mod soundness;
pub mod spelling;
pub mod statements;
pub mod stdlib;
pub mod symbols;
pub mod syntax;
pub mod testing;
pub mod version;
pub mod workspace;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Maximum words permitted per prose sentence (`S-DOC-3`).
pub const MAX_STE_WORDS: usize = 20;

/// Diagnostic severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Non-blocking compiler warning (`W001`–`W004`).
    Warning,
    /// Compile-time error exiting with code 3 (`E001`–`E054`).
    Error,
    /// Runtime fault exiting with code 2 (`F001`–`F011`).
    Fault,
}

/// Complete catalog entry describing a normative PRPL diagnostic code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogEntry {
    /// Normative code such as `"E003"`, `"W001"`, or `"F002"`.
    pub code: &'static str,
    /// Severity category.
    pub severity: Severity,
    /// Short plain-English summary (<= 20 words).
    pub summary: &'static str,
    /// Primary specification rule reference.
    pub rule: &'static str,
}

/// A single line-based text replacement emitted for `prpl fix` (`S-TOOL-2`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Patch {
    /// 1-based line number to patch.
    pub line: usize,
    /// Exact substring to replace on that line.
    pub replace: String,
    /// Replacement text.
    pub with: String,
}

/// Byte range in UTF-8 source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct Span {
    /// Inclusive start byte offset.
    pub start: usize,
    /// Exclusive end byte offset.
    pub end: usize,
}

/// A structured diagnostic adhering to `S-DIA-1` and `S-TOOL-2`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Normative code (`E001`–`E054`, `W001`–`W004`, `F001`–`F011`).
    pub code: String,
    /// Diagnostic severity.
    pub severity: Severity,
    /// Relative or display path of the source file.
    pub file: String,
    /// 1-based source line number.
    pub line: usize,
    /// Exact token range in the original UTF-8 source, when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
    /// Part 1: what failed.
    pub message: String,
    /// Part 2: why it failed.
    pub why: String,
    /// Part 3: one exact fix.
    pub fix: String,
    /// Optional automated patches for `prpl fix`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patch: Vec<Patch>,
}

impl Diagnostic {
    /// Create a new compile error diagnostic.
    pub fn error(
        code: impl Into<String>,
        file: impl Into<String>,
        line: usize,
        message: impl Into<String>,
        why: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            severity: Severity::Error,
            file: file.into(),
            line,
            message: message.into(),
            why: why.into(),
            fix: fix.into(),
            span: None,
            patch: Vec::new(),
        }
    }

    /// Create a new warning diagnostic.
    pub fn warning(
        code: impl Into<String>,
        file: impl Into<String>,
        line: usize,
        message: impl Into<String>,
        why: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            severity: Severity::Warning,
            file: file.into(),
            line,
            message: message.into(),
            why: why.into(),
            fix: fix.into(),
            span: None,
            patch: Vec::new(),
        }
    }

    /// Create a new runtime fault diagnostic.
    pub fn fault(
        code: impl Into<String>,
        file: impl Into<String>,
        line: usize,
        message: impl Into<String>,
        why: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            severity: Severity::Fault,
            file: file.into(),
            line,
            message: message.into(),
            why: why.into(),
            fix: fix.into(),
            span: None,
            patch: Vec::new(),
        }
    }

    /// Attach the token selected by the parser.
    #[must_use]
    pub const fn with_span(mut self, span: Option<Span>) -> Self {
        self.span = span;
        self
    }

    /// Attach an automated patch for `prpl fix`.
    #[must_use]
    pub fn with_patch(
        mut self,
        line: usize,
        replace: impl Into<String>,
        with: impl Into<String>,
    ) -> Self {
        self.patch.push(Patch {
            line,
            replace: replace.into(),
            with: with.into(),
        });
        self
    }

    /// Format in canonical 3-line plain English (`S-DIA-1`).
    pub fn format_plain(&self) -> String {
        let prefix = if self.file.is_empty() {
            String::new()
        } else {
            format!("{}: ", self.file)
        };
        format!(
            "{prefix}{}: {} (line {})\n{}\nFix: {}",
            self.code, self.message, self.line, self.why, self.fix
        )
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format_plain())
    }
}

/// Serialize a list of diagnostics to canonical JSON (`prpl check --json`, `S-TOOL-2`).
pub fn to_json(diags: &[Diagnostic]) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(diags)
}

/// Apply all patches from `diags` targeting `file` to `source`.
/// Returns `(patched_source, applied_patch_count)`.
pub fn apply_patches(source: &str, file: &str, diags: &[Diagnostic]) -> (String, usize) {
    let had_trailing_newline = source.ends_with('\n');
    let mut lines: Vec<String> = source.lines().map(ToOwned::to_owned).collect();
    let mut by_line: BTreeMap<usize, Vec<&Patch>> = BTreeMap::new();
    for d in diags {
        if !file.is_empty() && !d.file.is_empty() && d.file != file {
            continue;
        }
        for p in &d.patch {
            by_line.entry(p.line).or_default().push(p);
        }
    }

    let mut applied = 0usize;
    for (line_no, patches) in by_line {
        if line_no == 0 || line_no > lines.len() {
            continue;
        }
        let target = &mut lines[line_no - 1];
        for p in patches {
            if !p.replace.is_empty() && target.contains(&p.replace) {
                *target = target.replacen(&p.replace, &p.with, 1);
                applied += 1;
            }
        }
    }

    let mut out = lines.join("\n");
    if had_trailing_newline && !out.is_empty() {
        out.push('\n');
    }
    (out, applied)
}

/// Count words in a sentence and validate the 20-word STE ceiling (`S-DOC-3`).
pub fn check_ste_sentence(sentence: &str) -> Result<usize, usize> {
    let words = sentence.split_whitespace().count();
    if words <= MAX_STE_WORDS {
        Ok(words)
    } else {
        Err(words)
    }
}

/// Look up a normative catalog entry by code.
pub fn lookup_code(code: &str) -> Option<&'static CatalogEntry> {
    CATALOG.iter().find(|e| e.code == code)
}

/// Complete normative PRPL diagnostic catalog (`E001`–`E054`, `W001`–`W004`, `F001`–`F011`).
pub use code::CATALOG;

/// Render the entire normative diagnostic catalog (`E001`–`E054`, `W001`–`W010`, `F001`–`F011`)
/// as plain-English Markdown tables directly from [`CATALOG`].
pub fn render_catalog_markdown() -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(out, "# Normative PRPL Diagnostic Catalog\n");
    let _ = writeln!(
        out,
        "This reference is generated directly from `prpl-diag::CATALOG` during E2E verification."
    );
    let _ = writeln!(
        out,
        "Every diagnostic reports the file, line, cause, and one plain-English fix.\n"
    );

    let sections = [
        (
            "Compile-Time Errors (`E001`–`E054`, Exit Code `3`)",
            Severity::Error,
        ),
        (
            "Warnings (`W001`–`W010`, Non-Blocking Unless Strict)",
            Severity::Warning,
        ),
        (
            "Runtime Faults (`F001`–`F011`, Exit Code `2`)",
            Severity::Fault,
        ),
    ];

    for (heading, sev) in sections {
        let _ = writeln!(out, "## {heading}\n");
        let _ = writeln!(out, "| Code | Rule | Meaning |");
        let _ = writeln!(out, "| :--- | :--- | :--- |");
        for entry in CATALOG.iter().filter(|e| e.severity == sev) {
            let _ = writeln!(
                out,
                "| `{}` | `{}` | {} |",
                entry.code, entry.rule, entry.summary
            );
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[test]
    fn all_catalog_summaries_obey_ste_word_limit() {
        assert_eq!(CATALOG.len(), 62);
        for entry in CATALOG {
            assert!(
                check_ste_sentence(entry.summary).is_ok(),
                "summary for {} exceeds {} words: {}",
                entry.code,
                MAX_STE_WORDS,
                entry.summary
            );
        }
    }

    #[rstest]
    #[case("E001", Severity::Error)]
    #[case("E054", Severity::Error)]
    #[case("W004", Severity::Warning)]
    #[case("F009", Severity::Fault)]
    #[case("F010", Severity::Fault)]
    #[case("F011", Severity::Fault)]
    fn catalog_lookup_finds_normative_codes(#[case] code: &str, #[case] expected: Severity) {
        let entry = lookup_code(code).expect("code must exist");
        assert_eq!(entry.severity, expected);
    }

    #[test]
    fn lookup_unknown_code_returns_none() {
        assert!(lookup_code("E999").is_none());
    }

    #[test]
    fn plain_and_json_formatting_match_contract() {
        let diag = Diagnostic::error(
            "E003",
            "main.prpl",
            4,
            "count cannot change",
            "You made count with let. A let value stays the same.",
            "on line 2, write let mut count = 0",
        )
        .with_patch(2, "let count = 0", "let mut count = 0");

        let rendered = diag.to_string();
        assert_eq!(
            rendered,
            "main.prpl: E003: count cannot change (line 4)\nYou made count with let. A let value stays the same.\nFix: on line 2, write let mut count = 0"
        );

        let json = to_json(&[diag]).expect("serialize json");
        assert!(json.contains("\"code\": \"E003\""));
        assert!(json.contains("\"replace\": \"let count = 0\""));
    }

    #[test]
    fn warning_and_fault_constructors_format_without_file() {
        let w = Diagnostic::warning(
            "W001",
            "",
            3,
            "hides error",
            "Fallback ignores error.",
            "Handle with is.",
        );
        assert_eq!(w.severity, Severity::Warning);
        assert!(w.format_plain().starts_with("W001: hides error (line 3)"));

        let f = Diagnostic::fault(
            "F002",
            "math.prpl",
            9,
            "overflow",
            "Sum passed max int.",
            "Use wider bounds.",
        );
        assert_eq!(f.severity, Severity::Fault);
        assert!(f.format_plain().contains("F002: overflow (line 9)"));
    }

    #[test]
    fn apply_patches_updates_exact_lines_and_ignores_other_files() {
        let src = "let count = 0\ncount += 1\n";
        let d1 = Diagnostic::error(
            "E003",
            "a.prpl",
            2,
            "cannot change",
            "Made with let.",
            "Add mut.",
        )
        .with_patch(1, "let count", "let mut count");
        let d2 = Diagnostic::error(
            "E003",
            "other.prpl",
            2,
            "cannot change",
            "Made with let.",
            "Add mut.",
        )
        .with_patch(1, "let count", "WRONG");
        let (out, count) = apply_patches(src, "a.prpl", &[d1, d2]);
        assert_eq!(count, 1);
        assert_eq!(out, "let mut count = 0\ncount += 1\n");
    }

    #[test]
    fn apply_patches_handles_bounds_empty_files_and_newlines() {
        // Line 0 and out-of-bounds line ignored; last line (line == lines.len()) applies; no trailing newline preserved.
        let src = "let a = 1\nlet b = 2";
        let d_bounds = Diagnostic::error("E003", "", 1, "m", "w", "f")
            .with_patch(0, "let a", "NO")
            .with_patch(3, "let b", "NO")
            .with_patch(2, "", "NO")
            .with_patch(2, "missing", "NO")
            .with_patch(2, "let b", "let mut b");
        let (out, count) = apply_patches(src, "a.prpl", &[d_bounds]);
        assert_eq!(count, 1);
        assert_eq!(out, "let a = 1\nlet mut b = 2");

        // Empty target file applies patch regardless of diagnostic file name.
        let d_any = Diagnostic::error("E003", "x.prpl", 1, "m", "w", "f").with_patch(
            1,
            "let a",
            "let mut a",
        );
        let (out2, count2) = apply_patches("let a = 1\n", "", &[d_any]);
        assert_eq!(count2, 1);
        assert_eq!(out2, "let mut a = 1\n");

        // Empty source with only newline stays empty (does not add extra newline).
        let (out3, count3) = apply_patches("\n", "a.prpl", &[]);
        assert_eq!(count3, 0);
        assert_eq!(out3, "");
    }

    #[test]
    fn ste_sentence_checker_rejects_over_20_words() {
        let ok = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty";
        assert_eq!(check_ste_sentence(ok), Ok(20));
        let bad = format!("{ok} twentyone");
        assert_eq!(check_ste_sentence(&bad), Err(21));
    }
}
