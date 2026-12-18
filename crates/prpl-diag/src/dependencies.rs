//! Dependencies diagnostics.

use crate::Diagnostic;

/// Missing hash directory.
pub fn missing_hash_directory(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        "package directory not found for hashing",
        "The expected dependency directory does not exist.",
        "Run prpl lock to refresh dependency trees.",
    )
}

/// Unreadable hash file.
pub fn unreadable_hash_file(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        "cannot read package file for hashing",
        "Failed to read a file while verifying tree_sha256.",
        "Check file permissions in the dependency cache.",
    )
}

/// Missing source.
pub fn missing_source(source: impl Into<String>, source_line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        format!("dependency '{name}' has no source"),
        "A dependency must set version, path, or git.",
        "Specify version, path, or git for this dependency.",
    )
}

/// Unknown registry.
pub fn unknown_registry(
    source: impl Into<String>,
    source_line: usize,
    reg_name: &str,
    name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        format!("unknown registry '{reg_name}' for '{name}'"),
        "This registry name is not configured under [registries].",
        format!("Add {reg_name} = \"...\" under [registries] in pkg.toml."),
    )
}

/// Registry credentials.
pub fn registry_credentials(
    source: impl Into<String>,
    source_line: usize,
    reg_name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E035,
        source,
        source_line,
        format!("embedded credentials forbidden in registry '{reg_name}'"),
        "Registry URLs must never embed credentials.",
        "Set PRPL_REGISTRY_TOKEN or configure [auth] token_env in pkg.toml.",
    )
}

/// Offline registry.
pub fn offline_registry(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
    ver: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("offline cache miss for '{name}@{ver}'"),
        "Offline mode is enabled and this registry package is not cached locally.",
        "Run prpl lock while online or configure a local mirror under [mirrors].",
    )
}

/// Invalid version.
pub fn invalid_version(source: impl Into<String>, source_line: usize, ver: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        format!("invalid registry version '{ver}'"),
        "Registry versions must be valid SemVer strings without path separators or quotes.",
        "Use a valid SemVer version such as \"1.2.3\".",
    )
}

/// Unsafe curl config.
pub fn unsafe_curl_config(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E035,
        source,
        source_line,
        "control characters forbidden in curl auth/URL configuration",
        "Newlines and NUL bytes cannot appear in registry URLs or auth tokens.",
        "Remove control characters from the registry URL and auth environment variables.",
    )
}

/// Insecure registry.
pub fn insecure_registry(
    source: impl Into<String>,
    source_line: usize,
    reg_name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E035,
        source,
        source_line,
        format!("refusing to send Bearer token over plaintext HTTP to '{reg_name}'"),
        "Private registry authentication requires HTTPS transport.",
        "Change the registry URL to https:// before sending credentials.",
    )
}

/// Cache directory.
pub fn cache_directory(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        "cannot create registry cache directory",
        "Failed to prepare local cache directory for registry download.",
        "Check write permissions on the dependency cache folder.",
    )
}

/// Curl invocation.
pub fn curl_invocation(
    source: impl Into<String>,
    source_line: usize,
    reg_name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("failed to invoke curl for registry '{reg_name}'"),
        "The curl executable is required to download HTTPS registry packages.",
        "Install curl or configure a local mirror under [mirrors].",
    )
}

/// Fetch aborted.
pub fn fetch_aborted(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
    ver: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("registry fetch aborted for '{name}@{ver}'"),
        "The HTTPS registry download did not complete.",
        "Check network access and registry authentication environment variables.",
    )
}

/// Private fetch.
pub fn private_fetch(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
    ver: &str,
    details: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("private registry fetch failed for '{name}@{ver}'"),
        format!("Registry download failed: {details}"),
        "Verify the registry URL and PRPL_REGISTRY_TOKEN / [auth] env vars.",
    )
}

/// Archive inspection.
pub fn archive_inspection(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
    ver: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("cannot inspect registry archive for '{name}@{ver}'"),
        "tar failed while validating registry archive entries.",
        "Verify tar is installed and the archive is valid.",
    )
}

/// Archive listing.
pub fn archive_listing(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
    ver: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("corrupt registry archive for '{name}@{ver}'"),
        "Downloaded artifact.tar.gz could not be listed safely.",
        "Re-publish the package archive or verify registry integrity.",
    )
}

/// Unsafe archive entry.
pub fn unsafe_archive_entry(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
    ver: &str,
    entry_path: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E035,
        source,
        source_line,
        format!("unsafe archive entry rejected for '{name}@{ver}': {entry_path}"),
        "Registry tarballs must not contain symlinks, hardlinks, absolute paths, or '..'.",
        "Inspect the package archive for path traversal before installing.",
    )
}

/// Archive extraction.
pub fn archive_extraction(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
    ver: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("corrupt registry archive for '{name}@{ver}'"),
        "Downloaded artifact.tar.gz could not be extracted safely.",
        "Re-publish the package archive or verify registry integrity.",
    )
}

/// Invalid name.
pub fn invalid_name(source: impl Into<String>, source_line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("invalid dependency name '{name}'"),
        "Dependency names cannot contain path traversal or option flags.",
        "Use letters, digits, underscores, dots, or internal hyphens.",
    )
}

/// Unsafe git argument.
pub fn unsafe_git_argument(
    source: impl Into<String>,
    source_line: usize,
    label: &str,
    val: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("unsafe git {label} '{val}'"),
        "Git URLs and refs cannot start with '-' or contain control characters.",
        "Provide a valid repository URL, branch, tag, or commit hash.",
    )
}

/// Unsafe git subdir.
pub fn unsafe_git_subdir(source: impl Into<String>, source_line: usize, sub: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("unsafe git subdir '{sub}'"),
        "Subdir paths cannot escape the checked-out repository.",
        "Use a relative path inside the repository without '..'.",
    )
}

/// Escaping subdir.
pub fn escaping_subdir(source: impl Into<String>, source_line: usize, sub: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("git subdir '{sub}' escapes checkout"),
        "Symlink or path traversal left the dependency checkout.",
        "Use a clean relative directory inside the repository.",
    )
}

/// Offline git.
pub fn offline_git(source: impl Into<String>, source_line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("offline cache miss for git dependency '{name}'"),
        "Offline mode is enabled and this repository is not present in the local cache.",
        "Run prpl lock while online or configure a local mirror under [mirrors].",
    )
}

/// Dependency cache.
pub fn dependency_cache(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        "cannot create dependency cache directory",
        "Failed to create local cache directory for git checkout.",
        "Check write permissions for the cache directory.",
    )
}

/// Git credentials.
pub fn git_credentials(source: impl Into<String>, source_line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E035,
        source,
        source_line,
        format!("embedded credentials forbidden in git dependency '{name}'"),
        "Git URLs must never embed usernames, passwords, or tokens.",
        "Remove user:token@ from the git URL and set PRPL_GIT_TOKEN or PRPL_SSH_KEY.",
    )
}

/// Missing release.
pub fn missing_release(
    source: impl Into<String>,
    source_line: usize,
    selector: &str,
    name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E050,
        source,
        source_line,
        format!("no git tag matches release '{selector}' for '{name}'"),
        "The git repository has no matching SemVer release tag.",
        "Publish a SemVer tag like v1.0.0 or pin tag/rev explicitly.",
    )
}

/// Git invocation.
pub fn git_invocation(source: impl Into<String>, source_line: usize, dep_name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("failed to invoke git for '{dep_name}'"),
        "The git executable could not be started.",
        "Install git or use a local path dependency.",
    )
}

/// Git failure.
pub fn git_failure(
    source: impl Into<String>,
    source_line: usize,
    subcmd: &str,
    dep_name: &str,
    stderr: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("git {subcmd} failed for '{dep_name}'"),
        format!("git {subcmd} failed: {stderr}"),
        "Verify the repository URL, ref, and PRPL_GIT_TOKEN / PRPL_SSH_KEY env vars.",
    )
}

/// Dependency collision.
pub fn dependency_collision(
    source: impl Into<String>,
    source_line: usize,
    dep_alias: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E014,
        source,
        source_line,
        format!("package name '{dep_alias}' collides with local folder '{dep_alias}/'"),
        "A dependency and a local subpackage cannot share the same name.",
        format!("Rename the dependency or the local folder '{dep_alias}'."),
    )
}
