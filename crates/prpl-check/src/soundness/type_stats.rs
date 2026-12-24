//! Expression type inference statistics (`T7.1`, `prpl check --types`).
use super::SoundTy;
use prpl_syntax::ast::Expr;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Per-kind inference counts (`checked`, `any`, `unresolved`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct KindCounts {
    /// Concrete known types.
    pub checked: usize,
    /// Explicit `any` dynamic types.
    pub any: usize,
    /// Unresolved inference gaps (`SoundTy::Unknown`).
    pub unresolved: usize,
}

/// Stable inference counts for a single source program.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TypeStats {
    /// Source file path.
    pub source: String,
    /// Total concrete checked expressions.
    pub checked: usize,
    /// Total explicit `any` expressions.
    pub any: usize,
    /// Total unresolved expressions.
    pub unresolved: usize,
    /// Counts grouped deterministically by expression kind.
    pub by_kind: BTreeMap<&'static str, KindCounts>,
    #[serde(skip)]
    seen: BTreeSet<usize>,
}

impl TypeStats {
    /// Create an empty stats collector for `source`.
    pub fn new(source: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            ..Self::default()
        }
    }

    /// Record an expression's inferred type at most once per AST node.
    pub fn record(&mut self, expr: &Expr, ty: &SoundTy) {
        let key = std::ptr::from_ref(expr) as usize;
        if !self.seen.insert(key) {
            return;
        }
        let kind = expr_kind(expr);
        let entry = self.by_kind.entry(kind).or_default();
        match ty {
            SoundTy::Unknown => {
                self.unresolved += 1;
                entry.unresolved += 1;
            }
            SoundTy::Any => {
                self.any += 1;
                entry.any += 1;
            }
            _ => {
                self.checked += 1;
                entry.checked += 1;
            }
        }
    }
}

const fn expr_kind(expr: &Expr) -> &'static str {
    match expr {
        Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Decimal { .. }
        | Expr::Bool { .. }
        | Expr::Null { .. }
        | Expr::Str { .. } => "literal",
        Expr::Ident { .. } => "ident",
        Expr::List { .. } => "list",
        Expr::Record { .. } => "record",
        Expr::Unary { .. } => "unary",
        Expr::Binary { .. } => "binary",
        Expr::Ternary { .. } => "ternary",
        other => expr_kind_extra(other),
    }
}

const fn expr_kind_extra(expr: &Expr) -> &'static str {
    match expr {
        Expr::Field { .. } => "field",
        Expr::Index { .. } => "index",
        Expr::Call { .. } => "call",
        Expr::Pipe { .. } => "pipe",
        Expr::As { .. } => "as",
        Expr::Is { .. } => "is",
        Expr::Or { .. } => "or",
        Expr::For { .. } => "for",
        Expr::Lambda { .. } => "lambda",
        Expr::Range { .. } => "range",
        _ => "other",
    }
}
