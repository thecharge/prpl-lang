//! Expressions diagnostics.

use crate::Diagnostic;

/// Mixed Boolean, decimal and integer bit operands cannot be combined.
pub fn bit_type(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        "bitwise operations require integers",
        "Each operand must be an integer.",
        "Use && or || to combine Boolean values.",
    )
}

/// Both sides must be Boolean even if the second expression will not run.
pub fn logic_type(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        "logical disjunction requires Boolean operands",
        "Both operands must have type bool.",
        "Compare each value explicitly before combining the conditions.",
    )
}

/// A generic left operand cannot choose disjunction or recovery.
pub fn ambiguous_or(file: &str, line: usize, span: crate::Span) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        "ambiguous or on a generic value",
        "The declared type determines whether or means Boolean logic or recovery.",
        "Use bool and || for logic, or declare T? and supply a T fallback.",
    )
    .with_span(Some(span))
}

/// The declared parameter modes cannot be passed through a plain function type.
pub fn callback_mode(file: &str, line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        format!("'{name}' requires mutable or rest parameters"),
        "A function value takes a fixed number of ordinary arguments.",
        "Pass a function with fixed parameters or call this function directly.",
    )
}

/// A value binding shadows a function or is used directly as a function.
pub fn not_callable(file: &str, line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        format!("'{name}' is not callable"),
        "This name refers to a value without a function type.",
        "Use the value directly or call a function.",
    )
}

/// A call on a value for which no method is defined.
pub fn unknown_method(file: impl Into<String>, line: usize, ty: &str, method: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        file,
        line,
        format!("unknown method '{method}' on {ty}"),
        "This value has no method with that name.",
        "Check the receiver type and the spelling of the method.",
    )
}

/// Unknown std export.
pub fn unknown_std_export(
    source: impl Into<String>,
    source_line: usize,
    mod_name: &str,
    field: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        source,
        source_line,
        format!("{mod_name}.{field} is not defined"),
        format!("The standard module std/{mod_name} has no export named {field}."),
        format!("Check the exported names of std/{mod_name}."),
    )
}

/// A qualified country or currency constant is absent from the bundled snapshot.
pub fn unknown_registry_code(
    source: &str,
    line: usize,
    namespace: &str,
    field: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E002,
        source,
        line,
        format!("iso.{namespace}.{field} is not defined"),
        format!("The bundled {namespace} list has no entry named {field}."),
        format!("Select an uppercase code from iso.{namespace}."),
    )
}

/// Payload type.
pub fn payload_type(
    source: impl Into<String>,
    source_line: usize,
    mod_name: &str,
    field: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("wrong payload type for {mod_name}.{field}"),
        "Enum variant payload arguments must match the declared types.",
        "Pass a value of the declared payload type.",
    )
}

/// Board element.
pub fn board_element(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "board.put value does not match Board element type",
        "A Board<T> only accepts values of type T.",
        "Store a value matching the Board element type.",
    )
}

/// Shared explanation for malformed router declarations.
pub const ROUTER_RULES: &str =
    "Expected unique literal routes with uppercase methods and canonical paths.";

/// Invalid HTTP routing declaration or lookup.
pub fn router_arguments(source: impl Into<String>, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        line,
        "invalid HTTP route arguments",
        ROUTER_RULES,
        "Use http.Router([\"GET /items/:int\"]) and http.route(router, method, path).",
    )
}

/// Fixed http arguments.
pub fn fixed_http_arguments(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "invalid http.serve_fixed arguments",
        "The port must be an integer. The path and body must be text.",
        "Pass (port, path, body).",
    )
}

/// Data arguments.
pub fn data_arguments(source: impl Into<String>, source_line: usize, field: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("invalid arguments to data.{field}"),
        "The codec takes a value and a text format name. Parsing requires text or file contents.",
        "Pass the document or value followed by the format name.",
    )
}

/// Misplaced any.
pub fn misplaced_any(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "any() is only allowed inside test or prove blocks",
        "Production code cannot call any() value generators.",
        "Move any() into a test or prove block.",
    )
}

/// Matrix dimensions.
pub fn matrix_dimensions(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "matmul inner array dimensions do not match",
        "Matrix multiplication requires (M, K) x (K, N).",
        "Transpose or reshape one of the matrices so inner dimensions match.",
    )
}

/// Argument count.
pub fn argument_count(source: impl Into<String>, source_line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("wrong number of arguments in call to '{name}'"),
        "The call passes a different number of arguments than declared.",
        "Pass the declared number of arguments.",
    )
}

/// Mutable capture.
pub fn mutable_capture(source: impl Into<String>, source_line: usize, aname: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E004,
        source,
        source_line,
        format!("`cap` loop cannot pass outer '{aname}' as `mut`"),
        "Concurrent `cap` iterations cannot pass outside bindings as `mut`.",
        "Copy the value or collect results with `yield`.",
    )
}

/// Argument type.
pub fn argument_type(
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
        format!(
            "Expected `{expected}`, got `{actual}` (check `Data` boundary or `mut` invariance)."
        ),
        "Pass a value matching the parameter type.",
    )
}

/// Record type test.
pub fn record_type_test(source: impl Into<String>, source_line: usize, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("unsupported record type test for {name}"),
        "Record tests currently support required and optional scalar fields.",
        "Test a concrete record with plain int, float, text, or bool fields.",
    )
}

/// Unary minus.
pub fn unary_minus(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "unary minus requires a number",
        "Only int or float values can be negated.",
        "Use a numeric value with `-`.",
    )
}

/// List element type.
pub fn list_element_type(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "list elements must have the same type",
        "Every item in a PRPL list shares one element type.",
        "Keep all list items the same type.",
    )
}

/// Unhandled result field.
pub fn unhandled_result_field(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E006,
        source,
        source_line,
        "fallible result used without or or is",
        "A T or E value must be handled before reading fields.",
        "Handle the error with or return, or default, or if x is.",
    )
}

/// Field narrowing.
pub fn field_narrowing(source: impl Into<String>, source_line: usize, field: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("field {field} requires narrowing"),
        "The union members do not share this field with one type.",
        "Check the member with is before reading its fields.",
    )
}

/// Axis index.
pub fn axis_index(
    source: impl Into<String>,
    source_line: usize,
    axis: usize,
    iv: i64,
    dim_len: usize,
    last_index: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("axis {axis} index {iv} is out of bounds for size {dim_len}"),
        "Array dimensions are statically checked against constant indices.",
        format!("Use an index between 0 and {last_index}."),
    )
}

/// Filter type.
pub fn filter_type(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "filter predicate must return bool",
        "filter keeps items where the predicate returns true.",
        "Return a bool comparison from the filter lambda.",
    )
}

/// Element transformations must stay pure and statically typed.
pub fn frame_callback(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "frame.apply needs literal column types and a pure scalar function",
        "PRPL checks that each present cell can be transformed without side effects.",
        "Use a one-argument expression or typed function with arithmetic and immutable local values.",
    )
}

/// Fallback type.
pub fn fallback_type(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "default value after `or` has incompatible type",
        "Both sides of `or` give one value, so they need one type.",
        "Use a default of the same type.",
    )
}

/// Unchecked optional.
pub fn unchecked_optional(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "optional value used without null check",
        "An optional T? must be checked before arithmetic or comparison.",
        "Unwrap with or default or check with if x is null.",
    )
}

/// Unhandled result.
pub fn unhandled_result(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E006,
        source,
        source_line,
        "fallible result used without or or is",
        "Handle a T or E value before using it in an expression.",
        "Add or return or or default.",
    )
}

/// Opaque data.
pub fn opaque_data(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "opaque Data must be validated with as T",
        "External untyped Data cannot be used directly in operations.",
        "Validate the value using raw as T first.",
    )
}

/// The two operand types have no comparable alternatives.
pub fn disjoint_comparison(source: &str, line: usize, left: &str, right: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        line,
        format!("cannot compare `{left}` with `{right}`"),
        "Equality requires compatible types.",
        "Check the value's type or convert it before comparing.",
    )
}

/// Joining or ordering text requires text on both sides.
pub fn text_operands(source: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        line,
        "invalid text operation",
        "Text supports joining with + and comparison with other text.",
        "Convert both operands to text or use numeric operands for arithmetic.",
    )
}

/// Incompatible operands.
pub fn incompatible_operands(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "arithmetic needs compatible numeric operands",
        "A number cannot use a text or boolean operand.",
        "Convert the operand to the expected number type.",
    )
}

/// Array arithmetic must not round an operand implicitly.
pub fn array_operands(
    source: impl Into<String>,
    line: usize,
    left: &str,
    right: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        line,
        "array arithmetic needs compatible elements",
        format!("Cannot combine {left} and {right} automatically."),
        "Convert the elements to a common numeric type first.",
    )
}

/// Static array shape.
pub fn static_array_shape(
    source: impl Into<String>,
    source_line: usize,
    reason: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "incompatible static array shapes",
        reason,
        "Ensure array dimensions match or broadcast cleanly.",
    )
}

/// Unit mismatch.
pub fn unit_mismatch(
    source: impl Into<String>,
    source_line: usize,
    actual_unit: &str,
    expected_unit: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E012,
        source,
        source_line,
        format!("physical units '{actual_unit}' and '{expected_unit}' do not match"),
        "Only identical physical units can be added or compared.",
        "Convert both operands to the same physical unit.",
    )
}

/// Hidden error.
pub fn hidden_error(source: impl Into<String>, source_line: usize, err_name: &str) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W001,
        source,
        source_line,
        format!("the default after `or` hides the error {err_name}"),
        "A typed error says what went wrong. A default throws that away.",
        "Check it with `is`, or use `or return` to pass it on.",
    )
}

/// Explain which builtin argument conflicts with the registered signature.
pub fn builtin_argument(
    source: &str,
    line: usize,
    name: &str,
    position: usize,
    signature: &str,
    actual: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        line,
        format!("argument {position} of '{name}' has type {actual}"),
        format!("The declared signature is {signature}."),
        "Pass a value matching the parameter type.",
    )
}

/// Report insufficient evidence separately from a counterexample.
#[must_use]
pub fn inconclusive_trial(name: &str, accepted: usize, required: usize) -> String {
    format!(
        "INCONCLUSIVE {name}. Only {accepted} of {required} required trials satisfied the assumptions."
    )
}

/// Reject assumptions where the runtime cannot enforce proof conditions.
pub fn misplaced_assumption(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        "assume() requires a proof block",
        "An assumption restricts the inputs to a proof.",
        "Use assert() to check a condition at runtime.",
    )
}

/// Filter calls invoke their callback once for each element.
#[must_use]
pub fn filter_arity(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        "filter predicate must take one argument",
        "filter passes one item to the predicate.",
        "Use one parameter for the current item.",
    )
}
