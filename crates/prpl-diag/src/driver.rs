//! Driver diagnostics.

use crate::Diagnostic;

/// Internal error when specialization accepts an operation without a result type.
pub const UNBOXED_OPERATION_TYPE: &str = "unboxed operation needs a verified result type";
/// Internal error when an accepted operation lacks a native instruction.
pub const UNBOXED_OPERATION_SYMBOL: &str = "unboxed operation needs a native instruction";

/// A checked GPU function has no device lowering for its body.
pub fn gpu_kernel(source: &str, line: usize, message: String) -> Diagnostic {
    Diagnostic::error(
        crate::code::E022,
        source,
        line,
        message,
        "The device backend must match the complete kernel and its operand order.",
        "Use an affine integer return or a supported single array update.",
    )
}

/// Embedded memory profile.
pub fn embedded_memory_profile(
    source: impl Into<String>,
    source_line: usize,
    pkg_name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        source_line,
        format!("package '{pkg_name}' does not support fixed_slab for --profile embedded"),
        "Embedded profile requires fixed_slab in [memory].supported.",
        "Add \"fixed_slab\" to memory.supported in pkg.toml.",
    )
}

/// Source read.
pub fn source_read(
    source: impl Into<String>,
    source_line: usize,
    file: &str,
    e: &dyn std::fmt::Display,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        format!("cannot read {file}"),
        format!("File error: {e}"),
        "Check that the file path exists.",
    )
}
