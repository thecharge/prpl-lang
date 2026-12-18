//! Security diagnostics.

use crate::Diagnostic;

/// Weak crypto.
pub fn weak_crypto(source: impl Into<String>, source_line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E036,
        source,
        source_line,
        format!("weak cryptography '{name}' is forbidden"),
        "MD5, SHA-1, DES, RC4, and ECB are broken algorithms.",
        "Use SHA-256, BLAKE3, or AES-GCM instead.",
    )
}

/// Tainted sink.
pub fn tainted_sink(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
    warning: bool,
) -> Diagnostic {
    let message = format!("tainted data reaches sensitive sink '{name}'");
    let why = "External data stays tainted across as validation until sanitized.";
    let fix =
        "Use a sink-specific sanitizer like db.query_with, os.run, fs.safe_path, or html.escape.";
    if warning {
        Diagnostic::warning(crate::code::W001, source, source_line, message, why, fix)
    } else {
        Diagnostic::error(crate::code::E016, source, source_line, message, why, fix)
    }
}

/// Embedded secret.
pub fn embedded_secret(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E035,
        source,
        source_line,
        "hardcoded secret detected in source",
        "Secrets cannot appear in code and have no escape hatch.",
        "Load the secret at runtime using env(\"...\").",
    )
}

/// Embedded named secret.
pub fn embedded_named_secret(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E035,
        source,
        source_line,
        format!("hardcoded secret assigned to '{name}'"),
        "Secret literals are banned with zero escape hatches.",
        format!("Read '{name}' from env() instead of hardcoding it."),
    )
}

/// Source secret.
pub fn source_secret(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E035,
        source,
        source_line,
        "a secret is in the code",
        "Keys in code leak through version control.",
        "Move it to an environment variable.",
    )
}

/// Weak cryptography.
pub fn weak_cryptography(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E036,
        source,
        source_line,
        "weak crypto is used",
        "MD5, SHA-1, DES, RC4, and ECB are broken.",
        "Use SHA-256 or AES-GCM.",
    )
}
