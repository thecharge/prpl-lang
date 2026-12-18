//! Imports diagnostics.

use crate::Diagnostic;

/// Invalid lock syntax.
pub fn invalid_lock_syntax(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        "invalid prpl.lock syntax",
        "Could not parse prpl.lock as valid TOML.",
        "Restore a valid prpl.lock or regenerate it with prpl lock.",
    )
}

/// Tree hash.
pub fn tree_hash(
    source: impl Into<String>,
    source_line: usize,
    id: &str,
    expected_tree: &str,
    actual: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("lockfile tree_sha256 mismatch for '{id}'"),
        format!("Expected tree_sha256 {expected_tree}, got {actual}."),
        "Restore the dependency source or update prpl.lock intentionally.",
    )
}

/// Checksum.
pub fn checksum(
    source: impl Into<String>,
    source_line: usize,
    id: &str,
    expected_sha: &str,
    actual_sha: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E033,
        source,
        source_line,
        format!("lockfile checksum mismatch for '{id}'"),
        format!("Expected sha256 {expected_sha}, got {actual_sha}."),
        "Restore the dependency source or update prpl.lock intentionally.",
    )
}

/// Missing capability.
pub fn missing_capability(
    source: impl Into<String>,
    source_line: usize,
    cap: &str,
    path: &str,
    fix: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E015,
        source,
        source_line,
        format!("capability '{cap}' is required for {path}"),
        format!("This package does not declare {cap} in pkg.toml."),
        fix,
    )
}

/// Circular import.
pub fn circular_import(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E013,
        source,
        source_line,
        "circular package import detected",
        "Two packages cannot import each other in a cycle.",
        "Move shared definitions into a third package.",
    )
}

/// Non entry statement.
pub fn non_entry_statement(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E034,
        source,
        source_line,
        "statements are only allowed in the entry file",
        "Importing a package must not execute top-level statements.",
        "Move this statement into a function or into the entry file.",
    )
}

/// Private member.
pub fn private_member(
    source: impl Into<String>,
    source_line: usize,
    mod_name: &str,
    field: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        source,
        source_line,
        format!("{mod_name}.{field} is private"),
        format!("{field} is not marked export in package {mod_name}."),
        format!("Add `export` before {field} in package {mod_name}."),
    )
}

/// Private type.
pub fn private_type(
    source: impl Into<String>,
    source_line: usize,
    module: &str,
    member: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        source,
        source_line,
        format!("{module}.{member} is private"),
        format!("{member} is not marked export in package {module}."),
        format!("Add `export` before type {member} in package {module}."),
    )
}

/// Explain which permission the owning package must grant for a free call.
pub fn builtin_capability(file: &str, line: usize, cap: &str, name: &str) -> Diagnostic {
    let setting = match cap.split_once(':') {
        Some((key, level)) => format!("{key} = \"{level}\""),
        None => format!("{cap} = true"),
    };
    missing_capability(
        file,
        line,
        cap,
        name,
        format!("Set {setting} under [capabilities] in pkg.toml."),
    )
}

/// Freestanding WebAssembly cannot import host input or filesystem services.
pub fn freestanding_builtin(file: &str, line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E015,
        file,
        line,
        format!("Freestanding WebAssembly cannot call {name}()."),
        "This target has no host imports.",
        "Use WASI with the required permissions or supply the data in the program.",
    )
}
