//! Diagnostics for signed endpoints and runtime refinement failures.

use crate::Diagnostic;

/// Default message for text length refinements.
pub const TEXT_LENGTH_OUTSIDE_BOUNDS: &str = "text length outside declared bounds";

/// Do not silently interpret an overflowing dimension as an empty axis.
pub fn array_extent(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        file,
        line,
        "array dimension is too large",
        "An axis length must fit the index type.",
        "Use a smaller nonnegative dimension.",
    )
}

/// Report a literal outside the signed integer domain.
pub fn integer_literal_overflow(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        file,
        line,
        "invalid integer literal",
        "Decimal integers must fit in a signed 64-bit value.",
        format!(
            "Use {} through {} or a valid 64-bit binary or hexadecimal pattern.",
            i64::MIN,
            i64::MAX
        ),
    )
}

/// Report a wide integer literal that overflows its declared fixed-width integer type.
pub fn wide_literal_out_of_range(file: &str, line: usize, target_type: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E005,
        file,
        line,
        format!("integer literal is out of range for `{target_type}`"),
        "The literal exceeds the representable bounds of the declared fixed-width integer type.",
        format!("Use a value within the `{target_type}` range or widen the declared type."),
    )
}

/// Report a bound outside the signed integer domain.
pub fn integer_bound_overflow(file: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E001,
        file,
        line,
        "integer bound is out of range",
        "PRPL integer bounds use signed 64-bit values.",
        format!("Use an endpoint between {} and {}.", i64::MIN, i64::MAX),
    )
}

/// Format the default refinement message for every execution target.
pub fn range_message(lower: Option<&str>, upper: Option<&str>) -> String {
    let lower = lower.unwrap_or("any");
    let upper = upper.unwrap_or("any");
    format!("must be from {lower} to {upper}")
}

/// Attach the full record path to a runtime refinement failure.
pub fn field_failure(path: &[String], message: &str) -> String {
    format!("{}: {message}", path.join("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_range_has_one_label_per_missing_endpoint() {
        assert_eq!(range_message(None, Some("5")), "must be from any to 5");
        assert_eq!(range_message(Some("2"), None), "must be from 2 to any");
    }
}
