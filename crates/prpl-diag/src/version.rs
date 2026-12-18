//! Version diagnostics.

use crate::Diagnostic;

/// Reject an invalid channel instead of silently creating a stable release.
pub fn invalid_channel(source: &str, channel: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("invalid prerelease channel '{channel}'"),
        "A prerelease channel must follow SemVer.",
        "Use a channel such as alpha or beta.",
    )
}

/// Current version.
pub fn current_version(source: impl Into<String>, source_line: usize, current: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        format!("invalid current version '{current}'"),
        "Current package version must follow SemVer 2.0.0.",
        "Set package.version to a valid SemVer version.",
    )
}

/// Insufficient version bump.
pub fn insufficient_version_bump(
    source: impl Into<String>,
    source_line: usize,
    forced: &dyn std::fmt::Debug,
    min_bump: &dyn std::fmt::Debug,
    reason: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E051,
        source,
        source_line,
        format!("cannot force {forced:?} bump when {min_bump:?} is required"),
        reason,
        format!("Use prpl version --auto or bump {min_bump:?}."),
    )
}

/// Report a stale plan or an invalid package version field.
pub fn version_plan_mismatch(source: impl Into<String>, current: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        "cannot apply version plan",
        format!("Expected package.version to be the string '{current}' in a valid manifest."),
        "Check pkg.toml and compute a new version plan.",
    )
}

/// Report a missing or unreadable version manifest.
pub fn read_version_manifest(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        "cannot read pkg.toml for version update",
        "Expected pkg.toml in repository root.",
        "Run prpl version from a package directory.",
    )
}

/// Write version manifest.
pub fn write_version_manifest(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        "cannot write updated pkg.toml",
        "Failed to save the new version in pkg.toml.",
        "Check file write permissions.",
    )
}

/// Report an unreadable changelog before changing the manifest.
pub fn read_changelog(source: impl Into<String>) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        "cannot read changelog",
        "The changelog path must name a readable file.",
        "Check the changelog path and permissions.",
    )
}

/// Report a changelog write error.
pub fn write_changelog(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        "cannot write changelog",
        "Failed to update CHANGELOG.md.",
        "Check file write permissions.",
    )
}

/// Tag invocation.
pub fn tag_invocation(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        "failed to invoke git tag",
        "Git could not be started to create the release tag.",
        "Install git and retry prpl version --auto.",
    )
}

/// Tag failure.
pub fn tag_failure(source: impl Into<String>, source_line: usize, tag: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        format!("git tag '{tag}' failed"),
        "Git could not create the release tag.",
        "Ensure git user.name, user.email, and clean commits exist.",
    )
}
