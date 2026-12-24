//! Statements diagnostics.

use crate::Diagnostic;

/// Misplaced yield.
pub fn misplaced_yield(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E032,
        source,
        source_line,
        "yield has no place to go",
        "yield works in a generator or in a for loop used as a value.",
        "Use the loop as a value: let xs = for ...",
    )
}

/// Outside loop.
pub fn outside_loop(source: impl Into<String>, source_line: usize, kw: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E031,
        source,
        source_line,
        format!("{kw} is outside a loop"),
        format!("{kw} only works inside for."),
        "Remove it, or use return.",
    )
}

/// Short function mutation.
pub fn short_function_mutation(
    source: impl Into<String>,
    source_line: usize,
    root_name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E003,
        source,
        source_line,
        format!("{root_name} cannot change inside a short function"),
        "A short function copies the values it uses.",
        "Return the new value instead of changing it.",
    )
}

/// Assignment must identify a location on a mutable binding.
pub fn invalid_assignment_target(source: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        line,
        "invalid assignment target",
        "A write needs a binding, a record field or a single list or record index at each step.",
        "Bind the value with let mut and assign one field or element at a time.",
    )
}

/// Immutable binding.
pub fn immutable_binding(
    source: impl Into<String>,
    source_line: usize,
    root_name: &str,
    declaration_line: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E003,
        source,
        source_line,
        format!("{root_name} cannot change"),
        format!("You made {root_name} with let. A let value stays the same."),
        format!("on line {declaration_line}, write let mut {root_name}"),
    )
    .with_patch(
        declaration_line,
        format!("let {root_name}"),
        format!("let mut {root_name}"),
    )
}

/// Condition type.
pub fn condition_type(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "if condition must be bool",
        "PRPL requires an explicit true or false condition.",
        "Write a comparison like x > 0.",
    )
}

/// Return type.
pub fn return_type(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "return value has wrong type",
        "The returned value does not match the function return type.",
        "Return a value of the declared type.",
    )
}

/// Return type mismatch showing both expected and actual type names.
pub fn return_type_mismatch(
    source: impl Into<String>,
    source_line: usize,
    expected: &str,
    actual: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("return does not match {expected}; got {actual}"),
        "The returned value does not match the function return type.",
        "Return a value of the declared type.",
    )
}

/// Loop allocation.
pub fn loop_allocation(
    source: impl Into<String>,
    source_line: usize,
    root_name: &str,
) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W003,
        source,
        source_line,
        format!("each round of this loop keeps a new value of {root_name} in memory"),
        "A loop assigning a new record, list, or text to an outer let mut keeps older copies alive.",
        "Update fields in place or limit memory with mem.limit.",
    )
}

/// Text constraint.
pub fn text_constraint(
    source: impl Into<String>,
    source_line: usize,
    message: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        message,
        "The text literal violates its declared type.",
        "Use a value that satisfies the type.",
    )
}
