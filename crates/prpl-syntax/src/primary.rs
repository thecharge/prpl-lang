//! Borrowed primary expressions for type checking, lowering and evaluation.

use crate::ast::{Expr, RecordFieldInit, StrPart};

/// A literal or name, with the original source location where consumers need it.
#[derive(Clone, Copy)]
pub enum Primary<'a> {
    /// Signed integer and optional unit.
    Int(i64, Option<&'a str>),
    /// Wide integer literal (> 64-bit signed, up to 512-bit unsigned magnitude).
    WideInt([u64; 8], Option<&'a str>, usize),
    /// Floating-point number and optional unit.
    Float(f64, Option<&'a str>),
    /// Exact base-10 decimal literal.
    Decimal(&'a str),
    /// Boolean literal.
    Bool(bool),
    /// Null literal.
    Null,
    /// String segments and source line.
    Text(&'a [StrPart], usize),
    /// Binding name and source line.
    Name(&'a str, usize),
    /// List elements and source line.
    List(&'a [(bool, Expr)], usize),
    /// Record fields and source line.
    Record(&'a [RecordFieldInit], usize),
}

impl Expr {
    /// Select the identifier or field name responsible for a diagnostic.
    pub const fn name_span(&self) -> Option<crate::Span> {
        match self {
            Self::Ident { span, .. } | Self::Field { span, .. } => *span,
            _ => None,
        }
    }

    /// Borrow primary operands without copying their children.
    pub fn primary(&self) -> Option<Primary<'_>> {
        Some(match self {
            Self::Int { value, unit, .. } => Primary::Int(*value, unit.as_deref()),
            Self::WideInt { limbs, unit, line } => Primary::WideInt(*limbs, unit.as_deref(), *line),
            Self::Float { value, unit, .. } => Primary::Float(*value, unit.as_deref()),
            Self::Decimal { raw, .. } => Primary::Decimal(raw),
            Self::Bool { value, .. } => Primary::Bool(*value),
            Self::Null { .. } => Primary::Null,
            Self::Str { parts, line, .. } => Primary::Text(parts, *line),
            Self::Ident { name, line, .. } => Primary::Name(name, *line),
            Self::List { items, line } => Primary::List(items, *line),
            Self::Record { fields, line } => Primary::Record(fields, *line),
            _ => return None,
        })
    }
}
