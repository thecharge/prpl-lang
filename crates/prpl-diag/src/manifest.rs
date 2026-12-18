//! Manifest diagnostics.

use crate::Diagnostic;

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
