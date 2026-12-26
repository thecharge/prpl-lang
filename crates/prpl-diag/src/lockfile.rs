//! Lockfile diagnostics.

use crate::Diagnostic;

/// A workspace member was added, removed or changed since the last lock.
pub fn workspace_roots(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        1,
        "workspace members differ from prpl.lock",
        "A member, its manifest or its PRPL sources changed.",
        "Restore the recorded files or run prpl lock to accept the edits.",
    )
}

/// Serialize lock.
pub fn serialize_lock(
    source: impl Into<String>,
    source_line: usize,
    err: &dyn std::fmt::Display,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        "failed to serialize prpl.lock",
        format!("TOML serialization failed: {err}."),
        "Check lockfile fields and retry prpl lock.",
    )
}

/// Parse lock.
pub fn parse_lock(
    source: impl Into<String>,
    source_line: usize,
    err: &dyn std::fmt::Display,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        "invalid prpl.lock syntax",
        format!("Could not parse lockfile: {err}."),
        "Run prpl lock to regenerate prpl.lock.",
    )
}

/// Lock version.
pub fn lock_version(source: impl Into<String>, source_line: usize, version: u32) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("unsupported lockfile_version {version}"),
        "This toolchain requires lockfile_version = 1.",
        "Run prpl lock to upgrade prpl.lock.",
    )
}

/// Frozen package.
pub fn frozen_package(
    source: impl Into<String>,
    source_line: usize,
    package: &str,
    frozen_version: &dyn std::fmt::Display,
    fix_ver: &dyn std::fmt::Display,
    reason: &str,
) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W004,
        source,
        source_line,
        format!("frozen package '{package}' at {frozen_version} has security fix in {fix_ver}"),
        format!("Freeze reason: {reason}"),
        format!("Audit and unfreeze '{package}' to update to {fix_ver}."),
    )
}

/// Missing dependency.
pub fn missing_dependency(source: &str, id: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        1,
        format!("prpl.lock is missing dependency '{id}'"),
        "Frozen builds forbid resolving new unlocked dependencies.",
        "Run prpl lock locally and commit the updated prpl.lock.",
    )
}

/// Stale dependency.
pub fn stale_dependency(
    source: &str,
    id: &str,
    locked: &dyn std::fmt::Display,
    expected: &dyn std::fmt::Display,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        1,
        format!("prpl.lock is stale for '{id}': locked {locked} vs expected {expected}"),
        "pkg.toml requirements differ from prpl.lock.",
        "Run prpl lock to refresh prpl.lock.",
    )
}

/// Cached tree.
pub fn cached_tree(source: &str, package: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        1,
        format!("tree_sha256 mismatch for '{package}'"),
        "Cached dependency files differ from prpl.lock.",
        "Restore clean dependency files or re-verify source integrity.",
    )
}
