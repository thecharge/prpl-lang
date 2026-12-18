//! Diagnostics for budget settings.

use crate::Diagnostic;

/// Nonpositive budget.
pub fn nonpositive_budget(source: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        line,
        "mem.limit budget must be greater than zero",
        "A zero or negative memory budget cannot run any allocation.",
        "Pass a positive unit literal such as 14<MB> or 64<KB>.",
    )
}

/// Unknown byte unit.
pub fn unknown_byte_unit(source: &str, line: usize, u: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E012,
        source,
        line,
        format!("invalid memory unit '<{u}>' in mem.limit"),
        "mem.limit requires a byte unit (B, KB, MB, GB, TB, KiB, MiB, GiB, TiB).",
        "Use a byte unit literal such as 14<MB> or 512<KB>.",
    )
}

/// Missing byte unit.
pub fn missing_byte_unit(source: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E012,
        source,
        line,
        "invalid memory unit in mem.limit",
        "mem.limit requires an integer or byte unit (B, KB, MB, GB, TB).",
        "Use a byte unit literal such as 14<MB> or 64<KB>.",
    )
}

/// Negative budget.
pub fn negative_budget(source: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        line,
        "mem.limit budget cannot be negative",
        "Memory limits must be positive byte sizes.",
        "Pass a positive unit literal such as 14<MB>.",
    )
}

/// Invalid size.
pub fn invalid_size(source: &str, line: usize, raw: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        line,
        format!("invalid mem.limit budget '{raw}'"),
        "Memory budget strings must be a positive number with B, KB, MB, GB, or TB.",
        "Use a unit literal like 14<MB> or a valid size like \"64MB\".",
    )
}

/// Invalid budget type.
pub fn invalid_budget_type(source: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        line,
        "mem.limit budget must be a byte size",
        "mem.limit expects a byte unit literal (14<MB>), int, or size string.",
        "Pass a byte budget such as 14<MB>.",
    )
}
