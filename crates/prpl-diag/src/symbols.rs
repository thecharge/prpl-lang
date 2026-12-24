//! Symbols diagnostics.

use crate::Diagnostic;

/// Private symbol.
pub fn private_symbol(
    source: impl Into<String>,
    source_line: usize,
    symbol: &str,
    package: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        source,
        source_line,
        format!("'{symbol}' is private in package '{package}'"),
        "Only exported declarations are visible outside a package.",
        format!("Add export before {symbol} in package '{package}'."),
    )
}

/// Unknown symbol.
pub fn unknown_symbol(
    source: impl Into<String>,
    source_line: usize,
    symbol: &str,
    package: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        source,
        source_line,
        format!("unknown name '{symbol}' in package '{package}'"),
        format!("Package '{package}' does not define '{symbol}'."),
        "Check the spelling or export the missing declaration.",
    )
}

/// Unreadable source.
pub fn unreadable_source(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "cannot read source file",
        "The package loader could not read this file.",
        "Check file permissions and UTF-8 encoding.",
    )
}

/// Circular package.
pub fn circular_package(source: impl Into<String>, source_line: usize, key: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E013,
        source,
        source_line,
        format!("circular package import: {key}"),
        "Packages cannot depend on each other in a cycle.",
        "Move shared types into a third package.",
    )
}

/// Unreadable package.
pub fn unreadable_package(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "cannot open package directory",
        "The package directory does not exist or cannot be read.",
        "Check the package path in pkg.toml.",
    )
}

/// Duplicate signature.
pub fn duplicate_signature(
    source: impl Into<String>,
    source_line: usize,
    symbol: &str,
    first_file: &str,
    first_line: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E054,
        source,
        source_line,
        format!("duplicate function '{symbol}' with same first parameter"),
        format!("Already defined in {first_file} on line {first_line}."),
        "Rename one function or use distinct first-parameter types.",
    )
}

/// Duplicate symbol.
pub fn duplicate_symbol(
    source: impl Into<String>,
    source_line: usize,
    symbol: &str,
    first_file: &str,
    first_line: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E014,
        source,
        source_line,
        format!("duplicate name '{symbol}' in package"),
        format!("Already defined in {first_file} on line {first_line}."),
        "Rename one of the colliding declarations.",
    )
}

/// A renamed module no longer has its original binding in this file.
pub fn renamed_import(source: &str, line: usize, name: &str, replacement: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        source,
        line,
        format!("Unknown module name '{name}'."),
        format!("This file imports '{name}' as '{replacement}'."),
        format!("Replace '{name}' with '{replacement}' before the dot."),
    )
}

/// An explicit local module name conflicts with another file binding.
pub fn alias_collision(source: &str, line: usize, name: &str, other: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E014,
        source,
        line,
        format!("Local import name '{name}' collides with another binding."),
        format!("The same file binds '{name}' on line {other}."),
        "Choose a distinct name after 'as' and update its qualified references.",
    )
}

/// Import collision.
pub fn import_collision(
    source: impl Into<String>,
    source_line: usize,
    alias: &str,
    first_path: &str,
    second_path: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E014,
        source,
        source_line,
        format!("imported package name '{alias}' collides"),
        format!("Both '{first_path}' and '{second_path}' share this short name."),
        "Rename one dependency in pkg.toml.",
    )
}
