//! Testing diagnostics.

use crate::Diagnostic;

/// Mutation comment.
pub fn mutation_comment(
    source: impl Into<String>,
    source_line: usize,
    file_base: &str,
    line_no: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E044,
        source,
        source_line,
        format!(
            "{file_base}:{line_no}: a mutate skip needs a reason, like // mutate: skip \"same result when equal\""
        ),
        "Every mutation exclusion must explain why the line is excluded.",
        "Add a quoted plain-English reason after // mutate: skip.",
    )
}

/// Exclusion reason.
pub fn exclusion_reason(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E044,
        source,
        source_line,
        "@mutate exclusion requires a non-empty reason",
        "Every mutation exclusion must explain why the line is excluded.",
        "Write @mutate(\"reason\") with a plain-English reason.",
    )
}

/// Mutation reason.
pub fn mutation_reason(
    source: impl Into<String>,
    source_line: usize,
    file_base: &str,
    annotation_line: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E044,
        source,
        source_line,
        format!("{file_base}:{annotation_line}: @mutate_skip needs a reason"),
        "Every mutation exclusion must explain why the function is excluded.",
        "Write @mutate_skip(\"reason\").",
    )
}

/// Manifest exclusion reason.
pub fn manifest_exclusion_reason(
    source: impl Into<String>,
    source_line: usize,
    f: &str,
    line: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E044,
        source,
        source_line,
        format!("pkg.toml: the exclusion of {f}:{line} needs a reason"),
        "Every [[mutation.exclude]] entry must state a reason.",
        "Add reason = \"...\" to the exclusion entry.",
    )
}

/// Empty table.
pub fn empty_table(source: impl Into<String>, source_line: usize, test: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E042,
        source,
        source_line,
        format!("table test '{test}' has no cases"),
        "A table test must have at least one case.",
        "Add one or more entries to the case list.",
    )
}

/// Missing tier.
pub fn missing_tier(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E043,
        source,
        source_line,
        "missing required test tier coverage",
        "All three tiers (@unit, @integration, @e2e) must be non-empty.",
        "Add at least one test in each missing tier.",
    )
}

/// Coverage.
pub fn coverage(source: impl Into<String>, source_line: usize, pct: u8, min_pct: u8) -> Diagnostic {
    Diagnostic::error(
        crate::code::E040,
        source,
        source_line,
        format!("test coverage {pct}% is below minimum {min_pct}%"),
        "Coverage fell under the configured project gate.",
        "Add tests covering the unexecuted branches.",
    )
}
