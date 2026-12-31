//! Compliance diagnostics.

use crate::Diagnostic;

/// Duplicate function.
pub fn duplicate_function(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E054,
        source,
        source_line,
        format!("duplicate function '{function}'"),
        "Two functions in one package cannot share the same signature.",
        "Rename one function or change its first parameter type.",
    )
}

/// E2e required.
pub fn e2e_required(source: impl Into<String>, source_line: usize, test_name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E043,
        source,
        source_line,
        format!("testing.run starts a program, so the test \"{test_name}\" must be marked @e2e"),
        "Unit tests cannot start external programs.",
        "Add @e2e above the test block.",
    )
}

/// Invalid cluster config.
pub fn invalid_cluster_config(
    source: impl Into<String>,
    source_line: usize,
    err: &dyn std::fmt::Display,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        source_line,
        "invalid cluster.toml syntax",
        format!("Could not parse cluster.toml: {err}."),
        "Fix the TOML syntax in cluster.toml.",
    )
}

/// Missing gpu annotation.
pub fn missing_gpu_annotation(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E022,
        source,
        source_line,
        format!("gpu.run needs a function marked @gpu (got '{name}')"),
        "Only pure @gpu functions can run on the GPU.",
        format!("Add @gpu above fn {name}."),
    )
}

/// A GPU kernel referenced an unregistered or unavailable scalar operation.
pub fn gpu_math(
    source: &str,
    line: usize,
    kernel: &str,
    method: &str,
    precision: Option<&str>,
) -> Diagnostic {
    let reason = precision.map_or_else(
        || format!("unknown math operation 'math.{method}'"),
        |width| format!("unsupported {width} operation 'math.{method}'"),
    );
    Diagnostic::error(
        crate::code::E022,
        source,
        line,
        format!("@gpu function '{kernel}' cannot use {reason}"),
        "The device backend needs an implementation for this operation and precision.",
        "Check the math catalog and perform this calculation outside the GPU kernel.",
    )
}

/// Forbidden gpu operation.
pub fn forbidden_gpu_operation(
    source: impl Into<String>,
    source_line: usize,
    fn_name: &str,
    forbidden: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E022,
        source,
        source_line,
        format!("@gpu function '{fn_name}' cannot use {forbidden}"),
        "GPU kernels must stay pure with fixed buffers and zero IO.",
        "Move IO, allocation, or recursion outside the @gpu kernel.",
    )
}

/// Unsafe extern.
pub fn unsafe_extern(source: impl Into<String>, source_line: usize, function: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E015,
        source,
        source_line,
        format!("extern fn {function} needs @allow_unsafe"),
        "C code is outside the safety rules.",
        "Add @allow_unsafe(\"reason\") before it.",
    )
}

/// Unexplained mutation.
pub fn unexplained_mutation(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E018,
        source,
        source_line,
        "this value changes without a reason",
        "The mutation gate is error at this level.",
        "Add @allow_mutation(\"reason\") on the line before.",
    )
}

/// Empty annotation reason.
pub fn empty_annotation_reason(
    source: impl Into<String>,
    source_line: usize,
    annotation: &str,
    annotation_line: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E018,
        source,
        source_line,
        format!("@{annotation} requires a non-empty reason"),
        "Every escape hatch must explain why it is necessary.",
        format!("Write @{annotation}(\"brief reason\") on line {annotation_line}."),
    )
}

/// Parameter limit.
pub fn parameter_limit(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
    parameters: usize,
    limit: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E017,
        source,
        source_line,
        format!("function '{function}' has {parameters} parameters (max {limit})"),
        "Functions with too many parameters are hard to call safely.",
        "Group related parameters into a typed record.",
    )
}

/// Function length.
pub fn function_length(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
    lines: usize,
    limit: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E017,
        source,
        source_line,
        format!("function '{function}' has {lines} lines (max {limit})"),
        "Functions must stay short and readable.",
        "Split this function into smaller helper functions.",
    )
}

/// Complexity limit.
pub fn complexity_limit(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
    complexity: usize,
    limit: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E017,
        source,
        source_line,
        format!("function '{function}' has complexity {complexity} (max {limit})"),
        "High branching complexity makes code hard to verify.",
        "Extract helper functions to reduce branches.",
    )
}

/// Nesting limit.
pub fn nesting_limit(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
    max_nesting: usize,
    limit: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E017,
        source,
        source_line,
        format!("function '{function}' reaches nesting depth {max_nesting} (max {limit})"),
        "Deeply nested blocks hide control flow.",
        "Use early returns to flatten nested branches.",
    )
}

/// Retry requires idempotence.
pub fn retry_requires_idempotence(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E021,
        source,
        source_line,
        format!("retrying decorator on '{function}' requires @idempotent"),
        "Only idempotent functions can safely retry on failure.",
        "Add @idempotent above the function declaration.",
    )
}

/// Mutable function.
pub fn mutable_function(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E018,
        source,
        source_line,
        format!("{function} changes data without a reason"),
        "The mutation gate is error at this level.",
        format!("Add @allow_mutation(\"reason\") before fn {function}."),
    )
}

/// Escape limit.
pub fn escape_limit(
    source: impl Into<String>,
    source_line: usize,
    count: usize,
    max_escape_hatches: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E019,
        source,
        source_line,
        format!("package uses {count} escape hatches (limit {max_escape_hatches})"),
        "Escape hatches are strictly budgeted per package.",
        "Remove unnecessary escape hatches or refactor the flagged code.",
    )
}

/// File length.
pub fn file_length(
    source: impl Into<String>,
    source_line: usize,
    line_count: usize,
    limit: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E017,
        source,
        source_line,
        format!("file has {line_count} lines (max {limit})"),
        "Keep source files focused and under the line limit.",
        "Split this file into smaller modules.",
    )
}

/// Canonical format.
pub fn canonical_format(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E017,
        source,
        source_line,
        "source file is not canonically formatted",
        "Project [compliance] sets format = \"error\".",
        "Run `prpl fmt` to format this file.",
    )
}

/// Canonical format warning.
pub fn canonical_format_warning(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W001,
        source,
        source_line,
        "source file is not canonically formatted",
        "Project [compliance] sets format = \"warn\".",
        "Run `prpl fmt` to format this file.",
    )
}

/// Algorithm disallowed under `[security] crypto_profile = "pqc-cnsa2"` (or USG Dec 30, 2026).
pub fn cnsa2_forbidden_algorithm(
    source: impl Into<String>,
    source_line: usize,
    algorithm: &str,
    replacement: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E036,
        source,
        source_line,
        format!("algorithm '{algorithm}' is forbidden under crypto_profile = \"pqc-cnsa2\""),
        "CNSA 2.0 and USG Dec 30, 2026 policy ban classical standalone or deprecated public-key algorithms.",
        format!("Migrate to {replacement}."),
    )
}

/// Deprecation warning emitted under `[security] crypto_profile = "pqc-hybrid"`.
pub fn pqc_hybrid_deprecation(
    source: impl Into<String>,
    source_line: usize,
    algorithm: &str,
    deadline: &str,
    replacement: &str,
) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W001,
        source,
        source_line,
        format!("algorithm '{algorithm}' is deprecated under pqc-hybrid (deadline: {deadline})"),
        "Standalone classical public-key algorithms are scheduled for NIST/USG disallowance.",
        format!("Transition to {replacement}."),
    )
}
