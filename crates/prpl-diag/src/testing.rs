//! Testing diagnostics.

use crate::Diagnostic;

/// Both hard limits apply to the same VM trial, whichever expires first.
#[must_use]
pub fn vm_budget(limit_ms: u64, steps: u64) -> String {
    format!("test exceeded its {limit_ms} ms or {steps} step limit")
}

/// Report a wall clock timeout.
#[must_use]
pub fn timeout(limit_ms: u64) -> String {
    format!("test exceeded its time limit of {limit_ms} ms")
}

/// Keep both declaration sites when two tests expand to one name.
pub fn duplicate(file: &str, line: usize, name: &str, previous: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E042,
        file,
        line,
        format!("duplicate test '{name}' at {previous} and {file}:{line}"),
        "Each test in a package needs a unique name after table expansion.",
        "Rename one test or include a distinguishing field in its name.",
    )
}

/// Actual execution must agree with the requested test policy.
pub fn wrong_backend(wanted: &str, got: &str) -> String {
    format!("The test requested {wanted} memory but ran with {got}.")
}

/// Two rows of one table render the same name.
pub fn duplicate_case(
    name: &str,
    row: &str,
    file: &str,
    line: usize,
    first: usize,
    second: usize,
) -> String {
    format!(
        "{}: two cases of the test \"{name}\" are named \"{row}\" at {file}:{line} (rows {first} and {second})",
        crate::code::E042
    )
}

/// A snapshot update must survive the end of the command.
pub fn save_snapshot(file: &str, error: &dyn std::fmt::Display) -> Diagnostic {
    Diagnostic::error(
        crate::code::E042,
        file,
        1,
        "cannot save test snapshots",
        error.to_string(),
        "Check write access to the snapshot directory and run the test again.",
    )
}

/// Percentage fields and command arguments use the same interval.
pub const INVALID_MINIMUM: &str = "the minimum must be between 0 and 100";

/// An explicit entry must identify a local source.
pub fn invalid_entry(file: &str, entry: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        file,
        1,
        format!("invalid package entry '{entry}'"),
        "The entry must identify an existing PRPL file in this package.",
        "Set entry to the relative path of a .prpl file.",
    )
}

/// Checking an empty directory cannot establish a clean package.
pub fn no_sources(dir: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        dir,
        1,
        "no PRPL source files",
        "This directory contains no .prpl files.",
        "Choose a package directory or a .prpl file.",
    )
}

/// A score needs at least one observation when a positive minimum applies.
pub fn no_coverage(file: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E040,
        file,
        1,
        "no statements to measure",
        "The package requires statement coverage.",
        "Include the package sources and run their tests.",
    )
}

/// A mutation run cannot give a passing score for a failing baseline.
pub fn mutation_baseline(file: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E041,
        file,
        1,
        "tests must pass before mutation",
        "There must be at least one passing test and no failures before changing the code.",
        "Run prpl test and fix the test suite first.",
    )
}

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

/// Invalid case name expression.
pub const TABLE_TITLE: &str = "the name contains an invalid expression";
/// Discovery could not prepare an ordinary PRPL value for each row.
pub const TABLE_VALUES: &str = "use a table of data values that both engines can read";

/// Fault text for a test result. Keep the underlying code in the structured report.
#[must_use]
pub fn fault(code: &str, message: &str) -> String {
    if message.starts_with(crate::code::E043) {
        message.to_owned()
    } else {
        format!("{code}: {message}")
    }
}

/// Failed to enumerate or label the rows of a table.
pub fn table_error(file: &str, line: usize, test: &str, reason: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E042,
        file,
        line,
        format!("cannot prepare table test '{test}': {reason}"),
        "Each row and its name must be available before the test runs.",
        "Check the expression after 'in' and the fields used in the test name.",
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

/// Unsatisfiable or unsupported generators cannot pass a test.
pub const NO_SAMPLE: &str = "could not generate a value satisfying the declared type and checks";

/// Show a repeatable failing property input.
pub fn property_failure(error: &str, seed: u64, values: &str) -> String {
    format!("{error} (seed {seed}, {values})")
}

/// Give the failing site when a generator cannot meet a constraint.
pub fn generation_failure(name: &str, seed: u64) -> String {
    format!(
        "{}: {NO_SAMPLE} for '{name}' (seed {seed})",
        crate::code::E042
    )
}

/// Diagnose a direct operation before executing any test.
pub fn unit_operation(file: &str, line: usize, message: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E043,
        file,
        line,
        message.strip_prefix("E043: ").unwrap_or(message),
        "Unit tests run without external services or file access.",
        "Move the operation into an integration test or an end-to-end test.",
    )
}

/// Identify a database operation.
pub fn unit_database(name: &str) -> String {
    format!("E043: the unit test \"{name}\" uses a database. Mark it @integration or @e2e.")
}

/// Identify an external process launch.
pub fn unit_process(name: &str) -> String {
    format!("E043: the unit test \"{name}\" starts a process. Mark it @integration or @e2e.")
}

/// The saved input cannot be parsed without losing observations.
pub const MALFORMED_SNAPSHOT: &str = "invalid snapshot file or label";

/// Surface a snapshot read error before replacing the file.
pub fn read_snapshot(key: &str, error: &std::io::Error) -> String {
    format!("cannot read snapshot '{key}': {error}")
}
