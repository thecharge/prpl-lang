//! Runtime integer refinements on explicit fields of a typed record literal.

mod merged;
pub use merged::{MergedRange, RangeField, merged_ranges};

use crate::ast::{Expr, RecordFieldInit, TypeDecl, TypeExpr};
use std::collections::{BTreeMap, BTreeSet};

/// Each index identifies one surviving initializer in source order.
pub type FieldGuards = BTreeMap<usize, FieldGuard>;

/// A guard carries the field name for structural checking and its initializer for execution.
pub struct FieldGuard {
    /// Field containing this guarded value.
    pub name: String,
    /// Nested fields or the integer refinement at this location.
    pub check: FieldCheck,
}

/// The same refinement is consumed by the checker, native lowering, and VM.
pub enum FieldCheck {
    /// Runtime scalar guard, including the complete path in the failure message.
    Integer(Box<TypeExpr>),
    /// Descend into an explicitly initialized record.
    Record(FieldGuards),
}

/// Find computed leaves. Later spreads and duplicate fields take precedence.
pub fn field_guards<'a>(
    value: &Expr,
    annotation: Option<&'a TypeExpr>,
    lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
) -> FieldGuards {
    annotation
        .and_then(|ty| record(value, ty, &lookup, &mut Vec::new()))
        .unwrap_or_default()
}

fn record<'a>(
    value: &Expr,
    ty: &'a TypeExpr,
    lookup: &impl Fn(&str) -> Option<&'a TypeDecl>,
    path: &mut Vec<String>,
) -> Option<FieldGuards> {
    let Expr::Record { fields, .. } = value else {
        return None;
    };
    let TypeExpr::Record(declared) = crate::aliases::resolve_simple(ty, lookup)? else {
        return None;
    };
    let mut guards = FieldGuards::new();
    let mut visited = BTreeSet::new();
    for (index, field) in fields.iter().enumerate().rev() {
        let RecordFieldInit::Field { name, value } = field else {
            break;
        };
        if !visited.insert(name) {
            continue;
        }
        let Some(decl) = declared.iter().find(|field| field.name == *name) else {
            continue;
        };
        path.push(name.clone());
        if let Some(check) = field_check(value, &decl.ty, lookup, path) {
            guards.insert(
                index,
                FieldGuard {
                    name: name.clone(),
                    check,
                },
            );
        }
        path.pop();
    }
    Some(guards)
}

fn field_check<'a>(
    value: &Expr,
    ty: &'a TypeExpr,
    lookup: &impl Fn(&str) -> Option<&'a TypeDecl>,
    path: &mut Vec<String>,
) -> Option<FieldCheck> {
    if let Some(fields) = record(value, ty, lookup, path) {
        return (!fields.is_empty()).then_some(FieldCheck::Record(fields));
    }
    if matches!(value, Expr::Int { .. })
        || matches!(value, Expr::Unary { expr, .. } if matches!(expr.as_ref(), Expr::Int { .. }))
    {
        return None;
    }
    let mut limits = crate::aliases::integer_limits(ty, lookup)?.clone();
    qualify_message(&mut limits, path);
    Some(FieldCheck::Integer(Box::new(limits)))
}

fn qualify_message(limits: &mut TypeExpr, path: &[String]) {
    if let Some(detail) = range_detail(limits)
        && let TypeExpr::Limits { message, .. } = limits
    {
        *message = Some(prpl_diag::range::field_failure(path, &detail));
    }
}

fn range_detail(limits: &TypeExpr) -> Option<String> {
    let TypeExpr::Limits {
        lo, hi, message, ..
    } = limits
    else {
        return None;
    };
    let label = |bound: &Option<crate::ast::LimitBound>| match bound {
        Some(crate::ast::LimitBound::Int(n)) => Some(n.to_string()),
        _ => None,
    };
    Some(message.clone().unwrap_or_else(|| {
        prpl_diag::range::range_message(label(lo).as_deref(), label(hi).as_deref())
    }))
}
