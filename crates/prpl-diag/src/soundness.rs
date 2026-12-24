//! Soundness diagnostics.

use crate::Diagnostic;

/// A finite record requires an existing key and writes require writable fields.
pub fn mapped_access(source: &str, line: usize, readonly: bool) -> Diagnostic {
    let (problem, repair) = if readonly {
        (
            "cannot assign through a readonly projection",
            "Use -readonly on a writable copy.",
        )
    } else {
        (
            "unknown key for a finite map",
            "Use a member of its key union or declare a text index.",
        )
    };
    Diagnostic::error(
        crate::code::E005,
        source,
        line,
        problem,
        "Each projected field keeps its declared access and value type.",
        repair,
    )
}

/// A named property must satisfy the dictionary's domain.
pub fn index_conflict(
    source: &str,
    line: usize,
    span: crate::Span,
    name: &str,
    actual: &str,
    expected: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        line,
        format!("field '{name}' has type {actual} outside the text index type {expected}"),
        "Reading this named field through a text key must satisfy the same index.",
        "Widen the index value type or put the dictionary in a separate field.",
    )
    .with_span(Some(span))
}

/// Only text values can name indexed fields.
pub fn text_index_required(source: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        line,
        "expected a text key",
        "This dictionary uses text keys.",
        "Supply a text expression between the brackets.",
    )
}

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

/// The same name was used twice in one binding scope.
pub fn repeated_binding(file: &str, line: usize, name: &str, first: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E014,
        file,
        line,
        format!("duplicate binding '{name}'"),
        format!("The first binding in this scope is on line {first}."),
        "Choose a different name or use '_' to discard an unused value.",
    )
}

/// Required arguments must be supplied before the optional tail.
pub fn parameter_order(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        "required parameter after an optional parameter or default",
        "Positional arguments can only omit parameters at the end.",
        "Move the required parameter before the optional ones.",
    )
}

/// A rest argument is the final list of supplied values.
pub fn rest_parameter(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        "invalid rest parameter",
        "A function can have one final rest parameter of list type, with no default.",
        "Write the final parameter as `...items: T[]`.",
    )
}

/// A positional spread must supply a rest parameter.
pub fn fixed_spread(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        "spread argument in a fixed position",
        "A spread can only fill a rest parameter.",
        "Pass each fixed argument separately.",
    )
}

/// Mutable parameters refer to a writable binding in the caller.
pub fn mutable_argument(file: &str, line: usize, misplaced: bool) -> Diagnostic {
    let (message, reason, fix) = if misplaced {
        (
            "unexpected `mut` argument",
            "Only mutable parameters accept this marker.",
            "Remove `mut` at this call.",
        )
    } else {
        (
            "mutable argument needs a writable name",
            "A mutable parameter changes the caller's binding.",
            "Pass a `let mut` binding or forward a mutable parameter.",
        )
    };
    Diagnostic::error(crate::code::E003, file, line, message, reason, fix)
}

/// A writable slot must support all writes promised by both declarations.
pub fn mutable_text_range(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        "different text limits on mutable argument",
        "The function can write any text its parameter allows.",
        "Give the binding and parameter the same text limits.",
    )
}

/// A saved stream cannot borrow a caller binding across traversals.
pub fn mutable_generator(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E003,
        file,
        line,
        "a generator cannot have a `mut` parameter",
        "A stream can outlive its caller and replay its original arguments on each read.",
        "Use a value parameter for a copy or pass a shared handle to share updates.",
    )
}

/// Two mutable parameters cannot write to one caller binding.
pub fn repeated_mutable_argument(file: &str, line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E003,
        file,
        line,
        format!("'{name}' is passed twice for mutation"),
        "Each mutable parameter needs its own binding.",
        "Pass two different mutable bindings or change the function to update one parameter.",
    )
}

/// A void expression produces no value to bind or pass.
pub fn void_value(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        "void expression has no value",
        "A function without a return type produces no usable value.",
        "Run the call as a statement or return a value from the function.",
    )
}

/// Type references must name a declared or built-in type.
pub fn unknown_type(file: &str, line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        file,
        line,
        format!("unknown type '{name}'"),
        "This type name is not declared or imported here.",
        "Declare the type, import its package, or fix the spelling.",
    )
}

/// Enum member references and type tests must name a declared variant.
pub fn unknown_enum_variant(file: &str, line: usize, enum_name: &str, variant: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        file,
        line,
        format!("unknown variant '{variant}' on enum '{enum_name}'"),
        "This enum does not declare that variant.",
        "Use a declared variant name from the enum definition.",
    )
}

/// Payload-bearing enum variants must be constructed with their fields.
pub fn missing_enum_payload(
    file: &str,
    line: usize,
    enum_name: &str,
    variant: &str,
    count: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        format!("variant '{enum_name}.{variant}' requires {count} payload argument(s)"),
        "This enum variant carries payload data.",
        "Call the variant constructor with the required payload arguments.",
    )
}

/// Explicit record fields cannot repeat in one literal.
pub fn duplicate_record_field(file: &str, line: usize, field: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        file,
        line,
        format!("duplicate record field '{field}'"),
        "Each explicit field name can appear only once in a record literal.",
        "Remove the repeated field or use a spread before overriding it.",
    )
}

/// Type names must be unique within one namespace.
pub fn duplicate_type_decl(file: &str, line: usize, name: &str, first: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E014,
        file,
        line,
        format!("duplicate type declaration '{name}' (first declared on line {first})"),
        "Each type name can be declared only once in this namespace.",
        "Rename one of the declarations or remove the duplicate.",
    )
}

/// Numeric, text, and collection limits must have lower <= upper.
pub fn inverted_limits(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        "inverted type limit: lower bound exceeds upper bound",
        "No value can satisfy a limit whose minimum exceeds its maximum.",
        "Make the lower bound less than or equal to the upper bound.",
    )
}

/// Physical unit annotations must use known unit symbols.
pub fn unknown_unit(file: &str, line: usize, unit: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E012,
        file,
        line,
        format!("unknown physical unit '{unit}'"),
        "The unit expression contains an unrecognized symbol or invalid syntax.",
        "Use standard SI or declared unit symbols.",
    )
}

/// A char value must contain exactly one Unicode scalar value.
pub fn invalid_char(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        "char literal must contain exactly one Unicode scalar",
        "A char holds a single Unicode scalar value, not zero or many.",
        "Use a single-character literal or change the type to text.",
    )
}

/// Type aliases cannot form a cycle that consumes no data.
pub fn alias_cycle(file: &str, line: usize, path: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E013,
        file,
        line,
        format!("cyclic type alias: {path}"),
        "A type alias cannot expand back to itself without consuming input.",
        "Replace one alias in the cycle with a concrete type or a record.",
    )
}

/// Recursive records and enums must have a finite base case.
pub fn uninhabited_type(file: &str, line: usize, name: &str, path: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        format!("unconstructible recursive type '{name}': {path}"),
        "Every path through this recursive type requires another instance.",
        "Break the cycle with an optional field, a list, or a terminating variant.",
    )
}
