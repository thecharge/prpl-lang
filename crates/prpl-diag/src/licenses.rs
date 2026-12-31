//! Licenses diagnostics.

use crate::Diagnostic;

/// License exception.
pub fn license_exception(
    source: impl Into<String>,
    source_line: usize,
    package: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E052,
        source,
        source_line,
        format!("invalid license exception reason for '{package}'"),
        "Each license exception requires a plain-English reason of 20 words or fewer.",
        "Write a clear reason under 20 words for this exception.",
    )
}

/// Missing license.
pub fn missing_license(
    source: impl Into<String>,
    source_line: usize,
    package: &str,
    chain_text: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E052,
        source,
        source_line,
        format!("unlicensed dependency '{package}' ({chain_text})"),
        "This package omits license and allow_unlicensed is false.",
        "Replace the dependency or add an explicit SPDX license.",
    )
}

/// Invalid license.
pub fn invalid_license(
    source: impl Into<String>,
    source_line: usize,
    raw_lic: &str,
    package: &str,
    chain_text: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E052,
        source,
        source_line,
        format!("invalid SPDX license '{raw_lic}' on '{package}'"),
        format!("Dependency chain {chain_text} has an invalid SPDX expression."),
        "Replace the dependency or fix its SPDX license field.",
    )
}

/// Disallowed license.
pub fn disallowed_license(
    source: impl Into<String>,
    source_line: usize,
    raw_lic: &str,
    package: &str,
    chain_text: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E052,
        source,
        source_line,
        format!("disallowed license '{raw_lic}' on '{package}' ({chain_text})"),
        "This license violates the active [licenses] allow or deny policy.",
        "Replace the package or add an audited [licenses] exception with reason.",
    )
}

/// Unmatched license exception warning.
pub fn unmatched_license_exception(
    source: impl Into<String>,
    source_line: usize,
    package: &str,
    license: &str,
) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W001,
        source,
        source_line,
        format!("license exception for '{package}' ({license}) matched no dependency"),
        "No resolved dependency matches this [licenses.exceptions] entry.",
        "Remove the unused exception or check its package name and license.",
    )
}
