//! Soundness diagnostics.

use crate::Diagnostic;

/// Type argument count.
pub fn type_argument_count(
    source: impl Into<String>,
    source_line: usize,
    name: &str,
    expected: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("{name} expects {expected} type argument(s)"),
        "The record declaration fixes the order and number of type arguments.",
        "Supply one type for each record parameter.",
    )
}

/// Unknown union member.
pub fn unknown_union_member(
    source: impl Into<String>,
    source_line: usize,
    member: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("unresolved union member {member}"),
        "Union aliases require known member types.",
        "Declare the member before the union alias.",
    )
}

/// Duplicate type parameter.
pub fn duplicate_type_parameter(
    source: impl Into<String>,
    source_line: usize,
    declaration: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("duplicate type parameter on {declaration}"),
        "Each record parameter needs a unique name.",
        "Rename the repeated parameter.",
    )
}

/// Outer write.
pub fn outer_write(source: impl Into<String>, source_line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E004,
        source,
        source_line,
        format!("cap loop cannot write outer value '{name}'"),
        "Concurrent cap iterations cannot mutate outside bindings.",
        "Yield values from the cap loop or use a Board<T>.",
    )
}

/// Forwarded result.
pub fn forwarded_result(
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
        "Both parts of a forwarded result must match the declared return type.",
        "Handle the error or return a compatible result.",
    )
}

/// Generic return mismatch.
pub fn generic_return_mismatch(
    source: impl Into<String>,
    source_line: usize,
    expected: &str,
    actual: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("expected generic return {expected}, got {actual}"),
        "The caller selects the return type argument.",
        "Return a value of that same type parameter.",
    )
}

/// Return mismatch.
pub fn return_mismatch(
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
        "The returned value must match the declared result type.",
        "Return a value of the declared type.",
    )
}

/// Return unit.
pub fn return_unit(
    source: impl Into<String>,
    source_line: usize,
    actual_unit: &str,
    expected_unit: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E012,
        source,
        source_line,
        format!("return unit '{actual_unit}' does not match declared '{expected_unit}'"),
        "Both sides must have the same unit.",
        "Convert the value to the declared unit before returning.",
    )
}

/// Array literal shape.
pub fn array_literal_shape(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "array literal shape does not match declared array dimensions",
        "Every fixed axis length must match the declared shape.",
        "Adjust the literal elements or declared array shape.",
    )
}

/// Unhandled fallible value.
pub fn unhandled_fallible_value(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E006,
        source,
        source_line,
        "fallible result used without `or` or `is`",
        "A `T or E` value must be handled before use.",
        "Handle the error with `or return`, `or default`, or `if x is`.",
    )
}

/// Assignment type.
pub fn assignment_type(
    source: impl Into<String>,
    source_line: usize,
    message: impl Into<String>,
    expected: &str,
    actual: &str,
    code: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error(
        code,
        source,
        source_line,
        message,
        format!("Expected `{expected}`, got `{actual}` (strict type and `mut` invariance apply)."),
        "Convert the value explicitly or match the declared type.",
    )
}

/// Missing variants.
pub fn missing_variants(
    source: impl Into<String>,
    source_line: usize,
    enum_name: &str,
    var_name: &str,
    missing: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E008,
        source,
        source_line,
        format!("enum '{enum_name}' check on '{var_name}' misses: {missing}"),
        "Every variant of an enum must be handled.",
        "Add if ... is branches for the missing enum variants.",
    )
}

/// No overload.
pub fn no_overload(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "no matching function overload for argument type",
        "None of the declared overloads accept this argument type.",
        "Pass a value matching one of the declared overload signatures.",
    )
}

/// Ambiguous overload.
pub fn ambiguous_overload(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E054,
        source,
        source_line,
        format!("ambiguous overload call to '{function}'"),
        "Two overloads match this call equally specifically regardless of file order.",
        "Add a more specific overload or narrow the argument type.",
    )
}

/// Missing return.
pub fn missing_return(source: impl Into<String>, source_line: usize, function: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E007,
        source,
        source_line,
        format!("function '{function}' can end without return"),
        "Every path in a typed function must return a value.",
        "Add a return statement at the end of the function.",
    )
}

/// Format a generic instantiation call-stack diagnostic (`S-TYP-14..16`).
pub fn generic_instantiation_error(
    code: &str,
    file: &str,
    line: usize,
    msg: &str,
    call_stack: &[(String, String, usize)],
    fix: &str,
) -> Diagnostic {
    let trace = call_stack
        .iter()
        .map(|(fn_inst, f, l)| format!("in {fn_inst} called at {f}:{l}"))
        .collect::<Vec<_>>()
        .join("; ");
    Diagnostic::error(code, file, line, msg, trace, fix)
}
