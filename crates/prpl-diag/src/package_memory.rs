//! Package memory diagnostics.

use crate::Diagnostic;

/// Memory preference.
pub fn memory_preference(
    source: impl Into<String>,
    source_line: usize,
    pkg_name: &str,
    pref: &str,
    assigned: &str,
) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W002,
        source,
        source_line,
        format!("package '{pkg_name}' prefers '{pref}' but uses '{assigned}'"),
        "Application cluster.toml overrides the package preferred memory backend.",
        format!("Set [memory.packages] {pkg_name} = \"{pref}\" or ignore if intended."),
    )
}
