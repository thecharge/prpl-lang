//! Workspace diagnostics.

use crate::Diagnostic;

/// Deprecated dependency.
pub fn deprecated_dependency(
    source: impl Into<String>,
    source_line: usize,
    package: &str,
    reason: impl Into<String>,
) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W001,
        source,
        source_line,
        format!("package '{package}' is deprecated"),
        reason,
        "Upgrade to the recommended replacement package.",
    )
}

/// Unavailable version.
pub fn unavailable_version(
    source: impl Into<String>,
    source_line: usize,
    dep_name: &str,
    target_ver: &dyn std::fmt::Display,
    requester: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        format!("package '{dep_name}' version {target_ver} not found"),
        format!("Requested by '{requester}', but missing from the package index."),
        "Check the version number or registry configuration.",
    )
}

/// Duplicate workspace member.
pub fn duplicate_workspace_member(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E014,
        source,
        source_line,
        format!("duplicate workspace member name '{name}'"),
        "Two workspace members share the same package name.",
        "Give each workspace member a unique package.name.",
    )
}

/// Frozen workspace package.
pub fn frozen_workspace_package(
    source: impl Into<String>,
    source_line: usize,
    id: &str,
    version: &dyn std::fmt::Display,
    fix_ver: &dyn std::fmt::Display,
    reason: &str,
) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W004,
        source,
        source_line,
        format!("frozen package '{id}' at {version} has security fix in {fix_ver}"),
        format!("Current freeze reason: {reason}"),
        format!("Review and upgrade '{id}' to {fix_ver} when safe."),
    )
}

/// Missing workspace.
pub fn missing_workspace(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        "missing [workspace] table",
        "Expected a workspace manifest with a [workspace] section.",
        "Add [workspace] with members = [...] to root pkg.toml.",
    )
}

/// Report unreadable workspace members.
pub fn unreadable_members(file: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        file,
        1,
        "failed to load workspace",
        "Workspace members could not be loaded.",
        "Check [workspace] members in pkg.toml.",
    )
}
