//! Syntax diagnostics.

use crate::Diagnostic;

/// A mapped record cannot be specialized.
pub fn mapping(source: &str, line: usize, span: crate::Span, detail: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        line,
        detail,
        "Each key must produce a unique field with a known type.",
        "Choose a finite key union, a record for keyof, or an unmodified text index.",
    )
    .with_span(Some(span))
}

/// Invalid or infinite domain.
pub const MAP_DOMAIN: &str = "expected a finite text union, enum or text domain";
/// A remap template can only mention the current key.
pub const MAP_REMAP: &str = "key template must reference only the mapped key";
/// Cannot iterate an unbounded set.
pub const OPEN_REMAP: &str = "cannot remap an open text domain";
/// Repeated output name.
pub fn duplicate_projection(name: &str) -> String {
    format!("duplicate mapped field {name:?}")
}
/// Invalid projection.
pub const MAP_VALUE: &str = "projection needs a record and its scoped field binder";
/// Bounded evaluation of recursive declarations.
pub const MAP_LIMIT: &str = "recursive or oversized mapped type, narrow the key domain";
/// Conflicting dimension or type parameter.
pub const MAP_BINDER: &str = "ambiguous mapped binder, rename it and its references to fieldKey";
/// Unknown arguments.
pub const MAP_ARGUMENTS: &str = "expected one type argument per mapped type parameter";

/// Signed modifiers need a matching marker.
pub fn map_modifier(source: &str, line: usize, span: crate::Span) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        line,
        "missing mapped modifier after sign",
        "A sign adds or removes a modifier.",
        "Write +readonly or -readonly before the binder and +? or -? after it.",
    )
    .with_span(Some(span))
}

/// A mapped declaration must describe the entire body.
pub fn mixed_map(source: &str, line: usize, span: crate::Span) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        line,
        "mapped and named fields cannot share a body",
        "A mapped body declares a field for each key.",
        "Use { [k in `a` | `b`]: int } & { test: int } or declare [k: text]: int.",
    )
    .with_span(Some(span))
}

/// An indefinite domain needs a dictionary or an explicit key union.
pub fn indefinite_map(source: &str, line: usize, span: crate::Span) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        line,
        "expected a key domain instead of some text",
        "An index signature checks all present fields, including named fields.",
        "Write [k: text]: int or combine { [k in `a` | `b`]: int } & { test: int }.",
    )
    .with_span(Some(span))
}

/// A type needs a constant text value or key.
pub fn static_text(source: &str, line: usize, span: crate::Span) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001, source, line,
        "expected constant text in a type",
        "A field key or literal type must be known before execution.",
        "Use a backtick literal or join constant text inside brackets. Use [k: text] for a dictionary.",
    ).with_span(Some(span))
}

/// An index binder must range over text.
pub fn index_domain(source: &str, line: usize, span: crate::Span) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        line,
        "expected a text index",
        "This index applies to every present text key.",
        "Write [k: text]: int for integer entries.",
    )
    .with_span(Some(span))
}

/// Point at each occurrence so editors can show both ends of a collision.
pub fn duplicate_key(
    source: &str,
    line: usize,
    span: crate::Span,
    name: &str,
    other: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        line,
        format!("duplicate record key {name:?}"),
        format!("Another declaration on line {other} identifies the same key."),
        "Keep one declaration for this key.",
    )
    .with_span(Some(span))
}

/// Text crosses line.
pub fn text_crosses_line(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "unterminated text literal",
        "Text literals must end before the end of the line.",
        "Add a closing double quote or use triple quotes.",
    )
}

/// Unterminated text.
pub fn unterminated_text(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "unterminated text literal",
        "Reached end of file before closing backtick.",
        "Add a closing backtick ` to end the text literal.",
    )
}

/// Legacy double or single quote string delimiter rejected.
pub fn legacy_quote_string(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "unsupported quote delimiter",
        "PRPL uses backticks (`...`) for all single-line and multiline text literals.",
        "Replace double or single quotes with backticks (`...`).",
    )
}

/// Unterminated raw text.
pub fn unterminated_raw_text(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "unterminated raw text literal",
        "Reached end of file before closing backtick.",
        "Add a closing backtick ` to end the raw text literal.",
    )
}

/// Interpolation cannot discard statements or silently substitute null.
pub fn invalid_interpolation(source: impl Into<String>, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        line,
        "expected one expression inside the braces",
        "Quoted text inserts the value of an expression between braces.",
        "Write one expression or use backticks for literal braces.",
    )
}

/// A multiline string ended inside an interpolation.
pub fn unterminated_interpolation(source: impl Into<String>, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        line,
        "unterminated interpolation",
        "The text ended inside an interpolation.",
        "Close the expression with a right brace.",
    )
}

/// Invalid hex or Unicode escape sequence inside a text literal.
pub fn invalid_escape(
    source: impl Into<String>,
    line: usize,
    span: crate::Span,
    detail: impl Into<String>,
    fix: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        line,
        detail,
        "Hex escapes need two hex digits and Unicode escapes need four non-surrogate hex digits.",
        fix,
    )
    .with_span(Some(span))
}

/// Unterminated multiline text.
pub fn unterminated_multiline_text(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "unterminated multiline text literal",
        "Reached end of file before closing triple quote.",
        "Add closing triple quotes.",
    )
}

/// Unexpected character.
pub fn unexpected_character(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "unexpected character",
        "This character is not valid in PRPL syntax.",
        "Remove or replace the invalid character.",
    )
}

/// Source length.
pub fn source_length(
    source: impl Into<String>,
    source_line: usize,
    max_bytes: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        format!("source file exceeds maximum size of {max_bytes} bytes"),
        "Large inputs are bounded to prevent compiler resource exhaustion.",
        "Split the file into smaller PRPL modules.",
    )
}

/// Nesting depth.
pub fn nesting_depth(
    source: impl Into<String>,
    source_line: usize,
    max_depth: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        format!("nesting depth exceeds maximum of {max_depth}"),
        "Deeply nested syntax is bounded to prevent stack overflow.",
        "Flatten deeply nested blocks, types, or expressions.",
    )
}

/// Expected token.
pub fn expected_token(
    source: impl Into<String>,
    source_line: usize,
    what: &str,
    token: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        format!("expected {what}"),
        format!("Found '{token}' instead of {what}."),
        format!("Add {what} here."),
    )
}

/// Reserved name.
pub fn reserved_name(
    source: impl Into<String>,
    source_line: usize,
    word: &str,
    context: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        format!("'{word}' is a reserved word"),
        "Reserved words cannot be used as names in PRPL.",
        format!("Rename {context} to a non-reserved word."),
    )
}

/// Expected name.
pub fn expected_name(
    source: impl Into<String>,
    source_line: usize,
    context: &str,
    token: &str,
) -> Diagnostic {
    let fix = if context == "name" {
        "Write a valid variable name (in `if x is Enum.Variant(v)`, bind a variable name `v`, never a literal, then assert `v == ...` inside the `if` block).".to_string()
    } else {
        format!("Write a valid {context} name.")
    };
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        format!("expected {context}"),
        format!("Found '{token}' instead of a name."),
        fix,
    )
}

/// Semicolon.
pub fn semicolon(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "semicolons are not allowed",
        "PRPL puts one statement on each line without semicolons.",
        "Remove the semicolon.",
    )
}

/// Expected newline.
pub fn expected_newline(source: impl Into<String>, source_line: usize, token: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "expected end of line",
        format!("Unexpected '{token}' after statement."),
        "Put the next statement on a new line.",
    )
}

/// Missing export.
pub fn missing_export(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "expected declaration after export",
        "Only type, enum, fn, or let can be exported.",
        "Write export fn, export type, export enum, or export let.",
    )
}

/// Expected text.
pub fn expected_text(
    source: impl Into<String>,
    source_line: usize,
    what: &str,
    token: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        format!("expected {what}"),
        format!("Found '{token}' instead of text."),
        format!("Write a quoted {what}."),
    )
}

/// Chained equality.
pub fn chained_equality(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "comparisons cannot chain",
        "PRPL forbids chained equality comparisons.",
        "Combine two comparisons with &&.",
    )
}

/// Chained comparison.
pub fn chained_comparison(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "comparisons cannot chain",
        "PRPL forbids chained comparisons like a < b < c.",
        "Write a < b && b < c instead.",
    )
}

/// Slice ellipsis.
pub fn slice_ellipsis(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "use '..' or '..=' for slices instead of '...'",
        "PRPL reserves '...' strictly for spread, rest, and variadic arguments.",
        "Write arr[a..b] for half-open slices or arr[a..=b] for inclusive slices.",
    )
}

/// Slice commas.
pub fn slice_commas(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "use '..' or '..=' for slices instead of ',,'",
        "Commas separate multi-axis indices, not slice bounds.",
        "Write arr[-1..=2] or arr[-1..=2:-1] for reverse slices.",
    )
}

/// Expected expression.
pub fn expected_expression(
    source: impl Into<String>,
    source_line: usize,
    token: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        source,
        source_line,
        "expected expression",
        format!("Found '{token}' where an expression was needed."),
        "Write a value, name, call, or literal.",
    )
}

/// Record composition.
pub fn record_composition(
    source: impl Into<String>,
    source_line: usize,
    message: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        message,
        "Record composition copies fields in source order.",
        "Use concrete records and check the field names.",
    )
}

/// Unknown record.
pub fn unknown_record(name: &str) -> String {
    format!("unknown record {name}")
}

/// Generic record.
pub fn generic_record(name: &str) -> String {
    format!("expected a concrete record, found generic {name}")
}

/// Cyclic record.
pub fn cyclic_record(name: &str) -> String {
    format!("cyclic or deeply nested record composition at {name}")
}

/// Unknown omit field.
pub fn unknown_omit_field(name: &str) -> String {
    format!("unknown Omit field {name}")
}

/// Expected a concrete record in this composition.
pub const CONCRETE_RECORD_REQUIRED: &str = "expected a concrete record in this composition";

/// Expected a record in this composition.
pub const RECORD_REQUIRED: &str = "expected a record in this composition";

/// Two different open constraints cannot silently replace one another.
pub const CONFLICTING_INDEXES: &str = "conflicting text indexes in record composition";

/// Omit expects a record and one or more field names.
pub const OMIT_ARGUMENTS: &str = "Omit expects a record and one or more field names";

/// Omit expects a plain field name.
pub const OMIT_KEY: &str = "Omit expects a plain field name";
