//! Expansion diagnostics.

use crate::Diagnostic;

/// Decorator nesting.
pub fn decorator_nesting(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
    annotation: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E019,
        source,
        source_line,
        format!("@decorator '{function}' cannot use @{annotation}"),
        "Compile-time decorators cannot override security or quality invariants.",
        "Remove this escape-hatch decorator from the @decorator definition.",
    )
}

/// Mutable parameter.
pub fn mutable_parameter(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E018,
        source,
        source_line,
        format!("@decorator '{function}' cannot take mutable parameter"),
        "Compile-time decorators run in a pure, capability-free sandbox.",
        "Remove 'mut' from the decorator parameter.",
    )
}

/// Decorator steps.
pub fn decorator_steps(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E017,
        source,
        source_line,
        "compile-time decorator step limit exceeded",
        "Decorators run in a bounded compile-time sandbox.",
        "Simplify the decorator or reduce compile-time iterations.",
    )
}

/// Retry idempotence.
pub fn retry_idempotence(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E021,
        source,
        source_line,
        format!("@retry on '{function}' requires @idempotent"),
        "Only idempotent functions can be wrapped with @retry.",
        "Add @idempotent above the function declaration.",
    )
}

/// Retry limit.
pub fn retry_limit(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E017,
        source,
        source_line,
        "compile-time @retry attempt count exceeds sandbox limit",
        "Compile-time decorator expansion enforces bounded memory.",
        "Use a small positive integer retry count.",
    )
}

/// Decorator memory.
pub fn decorator_memory(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E017,
        source,
        source_line,
        "compile-time decorator memory limit exceeded",
        "Too many AST nodes synthesized during decorator expansion.",
        "Reduce decorator expansion size.",
    )
}

/// Mutable variable.
pub fn mutable_variable(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E018,
        source,
        source_line,
        format!("@decorator '{function}' cannot declare mutable variable"),
        "Compile-time decorators execute in a pure, capability-free sandbox.",
        "Use immutable bindings inside @decorator bodies.",
    )
}

/// Forbidden call.
pub fn forbidden_call(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
    name: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E015,
        source,
        source_line,
        format!("@decorator '{function}' cannot call '{name}'"),
        "Compile-time decorators run in a capability-free sandbox with zero I/O.",
        "Move I/O into the wrapped function or keep the decorator pure.",
    )
}

/// Specialization limit.
pub fn specialization_limit(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E017,
        source,
        source_line,
        "generic monomorphization limit exceeded",
        "Too many generic instantiations were requested in one compilation unit.",
        "Reduce recursive generic instantiations.",
    )
}

/// Function type arguments.
pub fn function_type_arguments(
    source: impl Into<String>,
    source_line: usize,
    function: &str,
    expected: usize,
    actual: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("generic function '{function}' expects {expected} type arguments, got {actual}"),
        "Generic specialization requires an exact type argument count.",
        "Pass the exact number of generic type arguments.",
    )
}

/// Type arguments.
pub fn type_arguments(
    source: impl Into<String>,
    source_line: usize,
    declaration: &str,
    expected: usize,
    actual: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        source,
        source_line,
        format!("generic type '{declaration}' expects {expected} type arguments, got {actual}"),
        "Generic type specialization requires an exact argument count.",
        "Pass the exact number of type parameters.",
    )
}
