//! Modules diagnostics.

use crate::Diagnostic;

/// Unknown module.
pub fn unknown_module(
    source: impl Into<String>,
    source_line: usize,
    module_path: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        source,
        source_line,
        format!("unknown standard module '{module_path}'"),
        "No built-in std/* module has this name.",
        "Check the module name against the 22 PRPL std/* modules.",
    )
}

/// Unsupported target.
pub fn unsupported_target(
    source: impl Into<String>,
    source_line: usize,
    module_path: &str,
    target: &dyn std::fmt::Debug,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E015,
        source,
        source_line,
        format!("module '{module_path}' is not supported on {target:?} target"),
        "This target profile does not provide the required OS or runtime facility.",
        "Remove this import or target a supported profile.",
    )
}
