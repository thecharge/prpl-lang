//! Normative diagnostic catalog (`E001`–`E054`, `W001`–`W004`, `F001`–`F009`),
//! Simplified Technical English formatter (`S-DIA-1`), JSON contract (`S-TOOL-2`),
//! and automated patch application (`prpl fix`).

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
    /// Runtime fault exiting with code 2 (`F001`–`F009`).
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

/// A structured diagnostic adhering to `S-DIA-1` and `S-TOOL-2`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Normative code (`E001`–`E054`, `W001`–`W004`, `F001`–`F009`).
    pub code: String,
    /// Diagnostic severity.
    pub severity: Severity,
    /// Relative or display path of the source file.
    pub file: String,
    /// 1-based source line number.
    pub line: usize,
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
            patch: Vec::new(),
        }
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

/// Complete normative PRPL diagnostic catalog (`E001`–`E054`, `W001`–`W004`, `F001`–`F009`).
pub const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        code: "E001",
        severity: Severity::Error,
        summary: "Syntax error or reserved word used as a name.",
        rule: "S-LEX-3",
    },
    CatalogEntry {
        code: "E002",
        severity: Severity::Error,
        summary: "Unknown name or private name of another package.",
        rule: "S-PKG-3",
    },
    CatalogEntry {
        code: "E003",
        severity: Severity::Error,
        summary: "A value without mut cannot change.",
        rule: "S-VAL-3",
    },
    CatalogEntry {
        code: "E004",
        severity: Severity::Error,
        summary: "A cap loop cannot change an outside value.",
        rule: "S-CON-4",
    },
    CatalogEntry {
        code: "E005",
        severity: Severity::Error,
        summary: "Wrong type, variance mismatch, or unchecked optional.",
        rule: "S-TYP-12",
    },
    CatalogEntry {
        code: "E006",
        severity: Severity::Error,
        summary: "Fallible result used without or or is.",
        rule: "S-ERR-5",
    },
    CatalogEntry {
        code: "E007",
        severity: Severity::Error,
        summary: "Function path can end without return.",
        rule: "S-SYN-7",
    },
    CatalogEntry {
        code: "E008",
        severity: Severity::Error,
        summary: "Not every enum choice is handled.",
        rule: "S-CTL-6",
    },
    CatalogEntry {
        code: "E009",
        severity: Severity::Error,
        summary: "Whole numbers cannot use slash division.",
        rule: "S-TYP-4",
    },
    CatalogEntry {
        code: "E010",
        severity: Severity::Error,
        summary: "Whole numbers and floats cannot mix.",
        rule: "S-TYP-3",
    },
    CatalogEntry {
        code: "E012",
        severity: Severity::Error,
        summary: "Physical units do not match.",
        rule: "S-TYP-29",
    },
    CatalogEntry {
        code: "E013",
        severity: Severity::Error,
        summary: "Packages form a circular import cycle.",
        rule: "S-PKG-10",
    },
    CatalogEntry {
        code: "E014",
        severity: Severity::Error,
        summary: "Two imported packages share one name.",
        rule: "S-PKG-7",
    },
    CatalogEntry {
        code: "E015",
        severity: Severity::Error,
        summary: "Package uses a capability it did not declare.",
        rule: "S-PKG-27",
    },
    CatalogEntry {
        code: "E016",
        severity: Severity::Error,
        summary: "Tainted data reaches a sensitive sink.",
        rule: "S-SEC-3",
    },
    CatalogEntry {
        code: "E017",
        severity: Severity::Error,
        summary: "Code quality gate limit is exceeded.",
        rule: "S-CMP-2",
    },
    CatalogEntry {
        code: "E018",
        severity: Severity::Error,
        summary: "Mutation needs an allow_mutation decorator with reason.",
        rule: "S-CMP-4",
    },
    CatalogEntry {
        code: "E019",
        severity: Severity::Error,
        summary: "Package exceeds its escape-hatch budget.",
        rule: "S-CMP-5",
    },
    CatalogEntry {
        code: "E021",
        severity: Severity::Error,
        summary: "Retrying decorator requires idempotent on target function.",
        rule: "S-DEC-7",
    },
    CatalogEntry {
        code: "E022",
        severity: Severity::Error,
        summary: "GPU kernel allocates, waits, recurses, or does IO.",
        rule: "S-L3-5",
    },
    CatalogEntry {
        code: "E030",
        severity: Severity::Error,
        summary: "Feature needs a higher PRPL level.",
        rule: "S-LVL-3",
    },
    CatalogEntry {
        code: "E031",
        severity: Severity::Error,
        summary: "skip or stop used outside a loop.",
        rule: "S-CTL-9",
    },
    CatalogEntry {
        code: "E032",
        severity: Severity::Error,
        summary: "yield used outside a generator or loop value.",
        rule: "S-CON-8",
    },
    CatalogEntry {
        code: "E033",
        severity: Severity::Error,
        summary: "Lockfile hash mismatch or stale frozen lock.",
        rule: "S-PKG-17",
    },
    CatalogEntry {
        code: "E034",
        severity: Severity::Error,
        summary: "Top-level statement appears outside the entry file.",
        rule: "S-PKG-4",
    },
    CatalogEntry {
        code: "E035",
        severity: Severity::Error,
        summary: "Likely secret found in source code.",
        rule: "S-SEC-5",
    },
    CatalogEntry {
        code: "E036",
        severity: Severity::Error,
        summary: "Weak cryptographic algorithm is banned.",
        rule: "S-SEC-5",
    },
    CatalogEntry {
        code: "E037",
        severity: Severity::Error,
        summary: "Book section title or kb.toml is missing.",
        rule: "S-KB-5",
    },
    CatalogEntry {
        code: "E038",
        severity: Severity::Error,
        summary: "Invalid or duplicate doc page path.",
        rule: "S-KB-1",
    },
    CatalogEntry {
        code: "E039",
        severity: Severity::Error,
        summary: "Doc page lacks title or exceeds 20 words.",
        rule: "S-KB-2",
    },
    CatalogEntry {
        code: "E040",
        severity: Severity::Error,
        summary: "Statement coverage is below min_coverage.",
        rule: "S-TST-5",
    },
    CatalogEntry {
        code: "E041",
        severity: Severity::Error,
        summary: "Mutation score is below minimum threshold.",
        rule: "S-TST-6",
    },
    CatalogEntry {
        code: "E042",
        severity: Severity::Error,
        summary: "Two table test cases share one name.",
        rule: "S-TST-7",
    },
    CatalogEntry {
        code: "E043",
        severity: Severity::Error,
        summary: "Test calls an API forbidden for its tier.",
        rule: "S-TST-11",
    },
    CatalogEntry {
        code: "E044",
        severity: Severity::Error,
        summary: "Mutation exclusion needs a plain-English reason.",
        rule: "S-TST-13",
    },
    CatalogEntry {
        code: "E045",
        severity: Severity::Error,
        summary: "Invalid section, key, or value in cluster.toml.",
        rule: "S-SET-1",
    },
    CatalogEntry {
        code: "E046",
        severity: Severity::Error,
        summary: "Growable work runs outside mem.limit in zero-storage mode.",
        rule: "S-MEM-20",
    },
    CatalogEntry {
        code: "E047",
        severity: Severity::Error,
        summary: "Board or ring lacks an explicit value type.",
        rule: "S-MEM-14",
    },
    CatalogEntry {
        code: "E048",
        severity: Severity::Error,
        summary: "Ring element type does not have fixed size.",
        rule: "S-MEM-22",
    },
    CatalogEntry {
        code: "E049",
        severity: Severity::Error,
        summary: "Package memory backend or zero-storage contract conflict.",
        rule: "S-MEM-11",
    },
    CatalogEntry {
        code: "E050",
        severity: Severity::Error,
        summary: "Invalid package metadata, branch policy, or dirty tree.",
        rule: "S-PKG-20",
    },
    CatalogEntry {
        code: "E051",
        severity: Severity::Error,
        summary: "Version bump is lower than compiler-proven breaking diff.",
        rule: "S-PKG-20",
    },
    CatalogEntry {
        code: "E052",
        severity: Severity::Error,
        summary: "Dependency license violates package license allowance.",
        rule: "S-PKG-26",
    },
    CatalogEntry {
        code: "E053",
        severity: Severity::Error,
        summary: "Invalid package freeze reason or MVS version conflict.",
        rule: "S-PKG-15",
    },
    CatalogEntry {
        code: "E054",
        severity: Severity::Error,
        summary: "Duplicate or ambiguous function overload definition.",
        rule: "S-FN-5",
    },
    CatalogEntry {
        code: "W001",
        severity: Severity::Warning,
        summary: "Default or expression hides a typed error.",
        rule: "S-ERR-6",
    },
    CatalogEntry {
        code: "W002",
        severity: Severity::Warning,
        summary: "Program overrides a library memory backend hint.",
        rule: "S-SET-4",
    },
    CatalogEntry {
        code: "W003",
        severity: Severity::Warning,
        summary: "Loop replaces an outer mutable list or record.",
        rule: "S-MEM-23",
    },
    CatalogEntry {
        code: "W004",
        severity: Severity::Warning,
        summary: "Newer security fix exists above frozen package version.",
        rule: "S-PKG-15",
    },
    CatalogEntry {
        code: "W010",
        severity: Severity::Warning,
        summary: "Possible spelling error or forbidden term in source or docs.",
        rule: "S-SPELL-1",
    },
    CatalogEntry {
        code: "F001",
        severity: Severity::Fault,
        summary: "Assertion condition evaluated to false.",
        rule: "S-ERR-7",
    },
    CatalogEntry {
        code: "F002",
        severity: Severity::Fault,
        summary: "Signed or unsigned whole-number arithmetic overflowed.",
        rule: "S-ERR-7",
    },
    CatalogEntry {
        code: "F003",
        severity: Severity::Fault,
        summary: "Index fell outside valid list or array bounds.",
        rule: "S-ERR-7",
    },
    CatalogEntry {
        code: "F004",
        severity: Severity::Fault,
        summary: "Division or remainder by zero.",
        rule: "S-ERR-7",
    },
    CatalogEntry {
        code: "F005",
        severity: Severity::Fault,
        summary: "Type limit check failed without as.",
        rule: "S-ERR-7",
    },
    CatalogEntry {
        code: "F006",
        severity: Severity::Fault,
        summary: "Execution exceeded the mutation step limit.",
        rule: "S-ERR-7",
    },
    CatalogEntry {
        code: "F007",
        severity: Severity::Fault,
        summary: "Test broke its tier boundary at run time.",
        rule: "S-ERR-7",
    },
    CatalogEntry {
        code: "F008",
        severity: Severity::Fault,
        summary: "Memory ran out outside every memory boundary.",
        rule: "S-ERR-7",
    },
    CatalogEntry {
        code: "F009",
        severity: Severity::Fault,
        summary: "Runtime array shapes did not match.",
        rule: "S-ERR-7",
    },
];

/// Render the entire normative diagnostic catalog (`E001`–`E054`, `W001`–`W010`, `F001`–`F009`)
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
            "Runtime Faults (`F001`–`F009`, Exit Code `2`)",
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
        assert_eq!(CATALOG.len(), 59);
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
