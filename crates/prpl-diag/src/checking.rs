//! Checking diagnostics.

use crate::Diagnostic;

/// Unknown name.
pub fn unknown_name(source: impl Into<String>, source_line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        source,
        source_line,
        format!("unknown name '{name}'"),
        "No value or function has this name in scope.",
        "Declare it with let or check the spelling.",
    )
}

/// Fallback outside loop.
pub fn fallback_outside_loop(
    source: impl Into<String>,
    source_line: usize,
    kw: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E031,
        source,
        source_line,
        format!("or {kw} is outside a loop"),
        format!("{kw} only works inside for."),
        "Use or return, or or exit.",
    )
}

/// Mixed numbers.
pub fn mixed_numbers(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E010,
        source,
        source_line,
        "int and float cannot mix",
        "PRPL never converts numbers silently.",
        "Convert explicitly with float(n) or int(x).",
    )
}

/// Integer division.
pub fn integer_division(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E009,
        source,
        source_line,
        "int / int is not allowed",
        "Slash division is for float values only.",
        "Use div(a, b) for whole-number division.",
    )
}

/// Undefined variant.
pub fn undefined_variant(source: impl Into<String>, source_line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        source,
        source_line,
        format!("{name} is not defined"),
        "Enum variants must be written with their enum name.",
        format!("Write EnumName.{name}(...) instead."),
    )
}

/// Language level.
pub fn language_level(
    source: impl Into<String>,
    source_line: usize,
    feature: &str,
    needed: u8,
    current: u8,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E030,
        source,
        source_line,
        format!("'{feature}' requires PRPL Level {needed}"),
        format!("This file runs at Level {current}."),
        format!("Set level = {needed} in pkg.toml."),
    )
}

/// Unknown field.
pub fn unknown_field(
    source: impl Into<String>,
    source_line: usize,
    record: &str,
    field: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("record {record} has no field {field}"),
        "This field is absent from the declared record type.",
        "Read a declared field or add it to the type.",
    )
}

/// Annotation required.
pub fn annotation_required(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E047,
        source,
        source_line,
        format!("'{name}' requires an explicit type annotation"),
        "Boards and rings need a fixed element type at declaration.",
        "Write let b: Board<T> = ... or let r: Ring<T> = ....",
    )
}

/// Ring element size.
pub fn ring_element_size(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E048,
        source,
        source_line,
        "Ring<T> element type must be fixed-size",
        "Rings store elements inline without dynamic heap growth.",
        "Use int, float, bool, or a fixed-size record inside Ring<T>.",
    )
}

/// Unbounded container.
pub fn unbounded_container(
    source: impl Into<String>,
    source_line: usize,
    kind: &str,
    fn_name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E046,
        source,
        source_line,
        format!("growable {kind} in '{fn_name}' outside `mem.limit`"),
        "Zero-storage mode requires `mem.limit` around growable work.",
        "Wrap this call or loop inside `mem.limit(14<MB>) { ... }`.",
    )
}

/// Replaced container.
pub fn replaced_container(source: impl Into<String>, source_line: usize, name: &str) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W003,
        source,
        source_line,
        format!("loop replaces outer mutable container '{name}'"),
        "Reassigning an outer container in a loop allocates repeatedly.",
        "Use Ring<T> or Buf<T> for bounded loop accumulation.",
    )
}
