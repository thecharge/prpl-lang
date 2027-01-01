//! Thin PRPL static type system and checker interface types (`crates/prpl-types`).
//!
//! Holds the pure data structures shared across `prpl-check`, `prpl-pir`, `prpl-opt`,
//! and codegen backends without pulling in full type-checking, soundness, or lint passes.

#[cfg(test)]
mod lib_tests;

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Expr, GuardScalar, RecordFieldDecl, StrPart};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Internal guard inserted only in checked unit test bodies and their helpers.
pub const IO_GUARD: &str = "$unit_io";

/// Static type representation inferred by `prpl-check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ty {
    /// 64-bit signed integer (`int`).
    Int,
    /// 64-bit IEEE 754 float (`float`).
    Float,
    /// Exact base-10 decimal (`decimal`).
    Decimal,
    /// UTF-8 string (`text`).
    Text,
    /// Boolean (`bool`).
    Bool,
    /// Unit/empty type (`void`).
    Void,
    /// Opaque external data (`read(...)`) that MUST pass through `as T`.
    Data,
    /// Named record type.
    Record(String),
    /// Homogeneous list `T[]`.
    List(Box<Ty>),
    /// Fallible result `T or ValidationError`.
    Result(Box<Ty>),
    /// Error placeholder preventing cascading diagnostics.
    Unknown,
}

/// Suspension coloring inferred by the `S-EXE-3` fixpoint pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitKind {
    /// Never suspends; compiles to native machine stack with zero overhead.
    Sync,
    /// May suspend on I/O, `cap`, `yield`, `board`, `sleep`, or `@stage`; compiles to a state machine.
    MayWait,
}

/// Checked field metadata for a record type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldInfo {
    /// Scalar shape for a runtime record guard, when supported.
    pub guard_scalar: Option<GuardScalar>,
    /// Whether a record may omit this field.
    pub optional: bool,
    /// Field name.
    pub name: String,
    /// Resolved field type.
    pub ty: Ty,
    /// Optional numeric or text length lower bound.
    pub min_bound: Option<i64>,
    /// Optional numeric or text length upper bound.
    pub max_bound: Option<i64>,
    /// Optional default string literal.
    pub default_text: Option<String>,
    /// Optional default integer literal.
    pub default_int: Option<i64>,
    /// Optional boolean literal, including an explicit false.
    pub default_bool: Option<bool>,
    /// IEEE bits preserve signed zero and allow exact schema comparisons.
    pub default_float_bits: Option<u64>,
}

impl FieldInfo {
    /// Whether a missing field can be filled from a scalar literal.
    #[must_use]
    pub const fn has_default(&self) -> bool {
        self.default_int.is_some()
            || self.default_text.is_some()
            || self.default_bool.is_some()
            || self.default_float_bits.is_some()
    }

    /// Resolve scalar defaults and optionality for named and inline record validators.
    #[must_use]
    pub fn from_decl(
        f: &RecordFieldDecl,
        ty: Ty,
        min_bound: Option<i64>,
        max_bound: Option<i64>,
    ) -> Self {
        let default_text = match &f.default {
            Some(Expr::Str { parts, .. }) => Some(
                parts
                    .iter()
                    .filter_map(|p| match p {
                        StrPart::Literal(s) => Some(s.as_str()),
                        StrPart::Interp(_) => None,
                    })
                    .collect::<String>(),
            ),
            _ => None,
        };
        let default_int = match &f.default {
            Some(Expr::Int { value, .. }) => Some(*value),
            _ => None,
        };
        Self {
            guard_scalar: f.guard_scalar(),
            optional: f.optional,
            name: f.name.clone(),
            ty,
            min_bound,
            max_bound,
            default_text,
            default_int,
            default_bool: match &f.default {
                Some(Expr::Bool { value, .. }) => Some(*value),
                _ => None,
            },
            default_float_bits: match &f.default {
                Some(Expr::Float { value, .. }) => Some(value.to_bits()),
                _ => None,
            },
        }
    }
}

/// Checked record schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordSchema {
    /// Type name.
    pub name: String,
    /// Fields in canonical order.
    pub fields: Vec<FieldInfo>,
}

/// Checked function signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FnSig {
    /// Parameter types.
    pub params: Vec<Ty>,
    /// Return type.
    pub ret: Ty,
}

/// Complete result of checking a PRPL program.
#[derive(Debug, Clone, Default)]
pub struct CheckResult {
    /// Resolved record schemas keyed by type name.
    pub records: BTreeMap<String, RecordSchema>,
    /// Resolved function signatures keyed by function name.
    pub functions: BTreeMap<String, FnSig>,
    /// Static diagnostics emitted before any code runs.
    pub diags: Vec<Diagnostic>,
}
