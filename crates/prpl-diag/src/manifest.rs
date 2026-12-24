//! Manifest diagnostics.

use crate::Diagnostic;

/// Invalid or missing host for configured network time.
pub const NTP_HOST: &str = "ntp.host must be an IP address or an ASCII host name";
/// A UDP service must have a nonzero port.
pub const NTP_PORT: &str = "ntp.port must be between 1 and 65535";
/// Maximum total lookup and exchange time.
pub const NTP_DEADLINE: &str = "ntp.deadline_ms must be between 1 and 10000";
/// Limit the number of additional sends.
pub const NTP_RETRIES: &str = "ntp.retries must be between 0 and 3";

/// Invalid manifest.
pub fn invalid_manifest(
    source: impl Into<String>,
    source_line: usize,
    err: &dyn std::fmt::Display,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        "invalid pkg.toml syntax",
        format!("Could not parse pkg.toml: {err}."),
        "Fix the TOML syntax in pkg.toml.",
    )
}

/// Field credentials.
pub fn field_credentials(source: impl Into<String>, source_line: usize, field: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E035,
        source,
        source_line,
        format!("embedded credentials forbidden in {field}"),
        "URLs in pkg.toml must never embed usernames, passwords, or tokens.",
        "Remove user:token@ from the URL and configure [auth] token_env or PRPL_GIT_TOKEN.",
    )
}

/// Invalid auth variable.
pub fn invalid_auth_variable(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
    sub: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E035,
        source,
        source_line,
        format!("invalid env var name in auth.{name}.{sub}"),
        "Auth fields must hold an uppercase environment variable NAME, never a raw secret.",
        "Set this field to a variable name like \"PRPL_GIT_TOKEN\".",
    )
}

/// Read manifest.
pub fn read_manifest(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        "cannot read pkg.toml",
        "No readable pkg.toml exists in this folder.",
        "Create a valid pkg.toml file in the package root.",
    )
}

/// Unsafe option.
pub fn unsafe_option(source: &str, field: &str, val: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("unsafe option-like value in {field}: '{val}'"),
        "URLs and git selectors must not start with '-' to prevent option injection.",
        "Use an explicit https://, ssh://, or safe relative path.",
    )
}

/// Missing package.
pub fn missing_package(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        "missing [package] section",
        "A pkg.toml must define [package] or [workspace].",
        "Add a [package] table with name and version.",
    )
}

/// Secret policy.
pub fn secret_policy(source: &str, setting: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("compliance.secrets cannot be '{setting}'"),
        "Hardcoded secret detection (E035) is a non-overridable security invariant.",
        "Set compliance.secrets = \"error\" or remove the override.",
    )
}

/// Weak crypto policy.
pub fn weak_crypto_policy(source: &str, setting: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("compliance.weak_crypto cannot be '{setting}'"),
        "Weak cryptography detection (E036) is a non-overridable security invariant.",
        "Set compliance.weak_crypto = \"error\" or remove the override.",
    )
}

/// Invalid name.
pub fn invalid_name(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        "invalid package name",
        "Package names use lowercase ASCII letters, digits, hyphens, or underscores.",
        "Set package.name to a lowercase ASCII identifier.",
    )
}

/// Invalid version.
pub fn invalid_version(source: &str, version: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("invalid SemVer version '{version}'"),
        "Package versions must follow strict SemVer 2.0.0.",
        "Write a version like \"1.0.0\".",
    )
}

/// Spec range.
pub fn spec_range(source: &str, range: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("invalid prpl spec range '{range}'"),
        "The prpl field must be a valid SemVer requirement.",
        "Write a range like \">=1.0, <2.0\".",
    )
}

/// Invalid level.
pub fn invalid_level(source: &str, level: u8) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("invalid language level {level}"),
        "PRPL supports only levels 1, 2, or 3.",
        "Set package.level to 1, 2, or 3.",
    )
}

/// Description length.
pub fn description_length(source: &str, words: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("description sentence has {words} words"),
        "Package descriptions must obey the 20-word plain-English limit.",
        "Shorten each description sentence to 20 words or fewer.",
    )
}

/// Missing description.
pub fn missing_description(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        "missing package description",
        "Publishable packages require a plain-English description.",
        "Add a short description field under [package].",
    )
}

/// Spdx.
pub fn spdx(source: &str, expr: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("invalid SPDX license '{expr}'"),
        "The license field must be a valid SPDX expression.",
        "Use a valid SPDX expression such as \"MIT\".",
    )
}

/// Missing license.
pub fn missing_license(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        "missing SPDX license",
        "Publishable packages require an explicit SPDX license.",
        "Set license = \"MIT\" under [package].",
    )
}

/// Missing license file.
pub fn missing_license_file(source: &str, lic_file: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("missing license_file '{lic_file}'"),
        "The declared license file does not exist in the package.",
        "Add the license file or fix package.license_file.",
    )
}

/// Missing owner.
pub fn missing_owner(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        "missing package owner",
        "Publishable packages require an explicit owner.",
        "Set package.owner to a person, team, or organization.",
    )
}

/// Missing authors.
pub fn missing_authors(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        "missing package authors",
        "Publishable packages require at least one author or maintainer.",
        "Add a [[package.authors]] entry with a name.",
    )
}

/// Empty author.
pub fn empty_author(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        "author entry has empty name",
        "Every author or maintainer must include a name.",
        "Set the name field on every author entry.",
    )
}

/// Unknown role.
pub fn unknown_role(source: &str, role: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("unknown author role '{role}'"),
        "Valid roles are owner, creator, maintainer, or contributor.",
        "Change author role to a supported value.",
    )
}

/// Signing mode.
pub fn signing_mode(source: &str, signing: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("unknown signing mode '{signing}'"),
        "Supported signing modes are sigstore, ssh, and gpg.",
        "Set provenance.signing to sigstore, ssh, or gpg.",
    )
}

/// Dirty tree.
pub fn dirty_tree(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        "git working tree is dirty",
        "Package provenance requires a clean git working tree.",
        "Commit or discard local changes before publishing.",
    )
}

/// Tag placeholder.
pub fn tag_placeholder(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        "release tag_format missing {version}",
        "Tag templates must include the {version} placeholder.",
        "Set release.tag_format to \"v{version}\" or \"{name}@v{version}\".",
    )
}

/// Auto version.
pub fn auto_version(source: &str, mode: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("invalid auto_version mode '{mode}'"),
        "Auto-versioning supports only compiler or manual mode.",
        "Set release.auto_version to \"compiler\" or \"manual\".",
    )
}

/// Channel.
pub fn channel(source: &str, channel: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("release channel '{channel}' is not allowed"),
        "This channel is absent from [release] channels.",
        "Use an allowed channel or update [release].",
    )
}

/// Release branch.
pub fn release_branch(source: &str, branch: &str, channel: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("branch '{branch}' cannot release '{channel}'"),
        "The current git branch violates [release] branch policy.",
        "Switch to an allowed release branch before releasing.",
    )
}

/// Unknown section or key in `pkg.toml` (`PKG1`).
pub fn unknown_key(
    source: &str,
    line: usize,
    section: &str,
    key: &str,
    suggestion: Option<&str>,
) -> Diagnostic {
    let where_str = if section.is_empty() {
        format!("top-level key '{key}'")
    } else {
        format!("key '{key}' in [{section}]")
    };
    let fix = match suggestion {
        Some(best) => format!("Did you mean '{best}'?"),
        None => "Remove the unsupported key from pkg.toml.".to_owned(),
    };
    Diagnostic::error(
        crate::code::E050,
        source,
        line,
        format!("unknown manifest {where_str}"),
        "Manifest settings only accept documented sections and keys.",
        fix,
    )
}

/// Invalid package edition (`PKG2`).
pub fn invalid_edition(source: &str, edition: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("unsupported package edition '{edition}'"),
        "This compiler supports only edition '2026'.",
        "Set package.edition to \"2026\" or remove the field.",
    )
}

/// Invalid package memory limit (`PKG3`).
pub fn invalid_memory_limit(source: &str, value: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("invalid memory.limit '{value}'"),
        "Memory limits must use a positive size such as '4MB' or '64KB'.",
        "Set memory.limit to a positive byte size with a unit.",
    )
}

/// Workspace member pattern matched no packages (`PKG5`).
pub fn unmatched_workspace_member(source: &str, pattern: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("workspace member pattern '{pattern}' matched no packages"),
        "Every entry in workspace.members must resolve to at least one package.",
        "Fix the member path or pattern in [workspace].",
    )
}

/// Workspace member path escapes workspace root (`PKG5`).
pub fn workspace_member_escape(source: &str, pattern: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("workspace member '{pattern}' escapes workspace root"),
        "Workspace members must stay inside the workspace directory.",
        "Use a relative path inside the workspace root.",
    )
}

/// Unknown inherited workspace dependency (`PKG6`).
pub fn unknown_workspace_dep(source: &str, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("workspace dependency '{name}' is not declared"),
        "Inherited dependencies must exist under [workspace.dependencies].",
        "Add the dependency to [workspace.dependencies] or specify it locally.",
    )
}

/// Conflicting source fields with `workspace = true` (`PKG6`).
pub fn conflicting_workspace_dep(source: &str, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        1,
        format!("dependency '{name}' cannot combine workspace = true with explicit source fields"),
        "Inherited workspace dependencies get their source and version from the workspace root.",
        "Remove path, git, version, or registry when workspace = true.",
    )
}
