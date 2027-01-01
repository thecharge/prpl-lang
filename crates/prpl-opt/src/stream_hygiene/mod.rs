//! Hygienic capture-avoiding alpha-renaming and binder verification for stream fusion (`PRPL-11`).
//!
//! Guarantees that fused `filter`/`map`/`reduce` pipelines never leak undeclared
//! lambda parameter binders (`prpl_v_r`) across record fields, nested lambdas,
//! comprehensions, or captures, and fail closed on any binder collision.

mod expr;
mod stmt;

use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirStmt};
use std::collections::BTreeSet;

/// Typed fail-closed error returned when hygienic alpha-renaming cannot prove safety.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HygieneError {
    /// The old lambda binder still appeared free after renaming.
    BinderEscaped,
    /// The fresh target binder collided with an inner declaration or lambda parameter.
    BinderCollision,
    /// A fusion lambda attempted to mutate its parameter binder.
    MutatedBinder,
    /// An unhandled PIR node was encountered during renaming.
    UnhandledNode,
}

impl HygieneError {
    /// Plain-English explanation for PCO fallback receipts.
    #[must_use]
    pub(crate) const fn reason(self) -> &'static str {
        match self {
            Self::BinderEscaped => "fusion binder escaped hygienic alpha-renaming",
            Self::BinderCollision => "fresh fusion binder collided with inner binding",
            Self::MutatedBinder => "fusion lambda mutates its parameter binder",
            Self::UnhandledNode => "unhandled PIR node in hygienic stream fusion",
        }
    }
}

/// Collect every identifier referenced or bound anywhere in `stmts` and `params`.
#[must_use]
pub(crate) fn collect_used_names(
    params: &[(String, prpl_types::Ty)],
    stmts: &[PirStmt],
) -> BTreeSet<String> {
    let mut names: BTreeSet<String> = params.iter().map(|(n, _)| n.clone()).collect();
    let _ = NameCollector(&mut names).block(stmts);
    names
}

struct NameCollector<'a>(&'a mut BTreeSet<String>);

impl Visitor for NameCollector<'_> {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            PirStmt::Let { name, .. }
            | PirStmt::Assign { name, .. }
            | PirStmt::ForRange { var: name, .. }
            | PirStmt::CapFor { var: name, .. }
            | PirStmt::LoadCsv { var_name: name, .. } => {
                self.0.insert(name.clone());
            }
            PirStmt::ForRecordList { var, list_var, .. } => {
                self.0.insert(var.clone());
                self.0.insert(list_var.clone());
            }
            PirStmt::ForEach { pat_names, .. }
            | PirStmt::LetPattern {
                names: pat_names, ..
            } => {
                self.0.extend(pat_names.iter().cloned());
            }
            PirStmt::AssignTarget { .. }
            | PirStmt::If { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
        walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Var(name, _) | PirExpr::Field { base: name, .. } | PirExpr::ListLen(name) => {
                self.0.insert(name.clone());
            }
            PirExpr::Lambda { params, .. } => {
                self.0.extend(params.iter().map(|(p, _)| p.clone()));
            }
            PirExpr::Int(_)
            | PirExpr::Word { .. }
            | PirExpr::Float(_)
            | PirExpr::Decimal(_)
            | PirExpr::Bool(_)
            | PirExpr::Null
            | PirExpr::Text(_)
            | PirExpr::Format(_)
            | PirExpr::List { .. }
            | PirExpr::RecordLit { .. }
            | PirExpr::CheckContract { .. }
            | PirExpr::CheckRecord { .. }
            | PirExpr::Ternary { .. }
            | PirExpr::Range { .. }
            | PirExpr::FieldExpr { .. }
            | PirExpr::Unary { .. }
            | PirExpr::Binary { .. }
            | PirExpr::Call { .. }
            | PirExpr::MethodCall { .. }
            | PirExpr::IndirectCall { .. }
            | PirExpr::Index { .. }
            | PirExpr::Slice { .. }
            | PirExpr::As { .. }
            | PirExpr::Quantity { .. }
            | PirExpr::CheckRange { .. }
            | PirExpr::Is { .. }
            | PirExpr::OrElse { .. }
            | PirExpr::Spread(_)
            | PirExpr::ForExpr(..) => {}
        }
        walk_expr(self, expr)
    }
}

/// Hygienically alpha-rename free occurrences of `from` to `to` in `expr`,
/// verifying afterward that `from` no longer appears free.
pub(crate) fn hygienic_rename_expr(
    expr_node: &PirExpr,
    from: &str,
    to: &str,
) -> Result<PirExpr, HygieneError> {
    if from == to {
        return Ok(expr_node.clone());
    }
    let renamed = expr::rename_expr(expr_node, from, to)?;
    if expr_has_free_var(&renamed, from) {
        return Err(HygieneError::BinderEscaped);
    }
    Ok(renamed)
}

/// Return `true` if `target` appears as a free variable anywhere inside `expr`.
#[must_use]
pub(crate) fn expr_has_free_var(expr_node: &PirExpr, target: &str) -> bool {
    FreeVarFinder { target }.expr(expr_node).is_err()
}

struct FreeVarFinder<'a> {
    target: &'a str,
}

impl Visitor for FreeVarFinder<'_> {
    type Break = ();

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Var(name, _) | PirExpr::Field { base: name, .. } | PirExpr::ListLen(name)
                if name == self.target =>
            {
                Err(())
            }
            PirExpr::Lambda { params, body, .. } => {
                if params.iter().any(|(p, _)| p == self.target) {
                    Ok(())
                } else {
                    self.block(body)
                }
            }
            _ => walk_expr(self, expr),
        }
    }

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            PirStmt::ForRange {
                var,
                start,
                end,
                body,
                ..
            }
            | PirStmt::CapFor {
                var,
                start,
                end,
                body,
                ..
            } => {
                self.pair(start, end)?;
                if var == self.target {
                    Ok(())
                } else {
                    self.block(body)
                }
            }
            PirStmt::ForEach {
                pat_names,
                iter,
                body,
                ..
            } => {
                self.expr(iter)?;
                if pat_names.iter().any(|p| p == self.target) {
                    Ok(())
                } else {
                    self.block(body)
                }
            }
            PirStmt::ForRecordList {
                var,
                list_var,
                body,
                ..
            } => {
                if list_var == self.target {
                    return Err(());
                }
                if var == self.target {
                    Ok(())
                } else {
                    self.block(body)
                }
            }
            PirStmt::Assign { name, value, .. } => {
                self.expr(value)?;
                if name == self.target { Err(()) } else { Ok(()) }
            }
            _ => walk_stmt(self, stmt),
        }
    }

    fn block(&mut self, body: &[PirStmt]) -> Result<(), ()> {
        for stmt in body {
            self.stmt(stmt)?;
            if stmt_shadows_name(stmt, self.target) {
                break;
            }
        }
        Ok(())
    }
}

pub(super) fn stmt_shadows_name(stmt: &PirStmt, name: &str) -> bool {
    match stmt {
        PirStmt::Let { name: bound, .. }
        | PirStmt::LoadCsv {
            var_name: bound, ..
        } => bound == name,
        PirStmt::LetPattern { names, .. } => names.iter().any(|b| b == name),
        PirStmt::Assign { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::If { .. }
        | PirStmt::ForRange { .. }
        | PirStmt::ForRecordList { .. }
        | PirStmt::ForEach { .. }
        | PirStmt::While { .. }
        | PirStmt::Forever { .. }
        | PirStmt::CapFor { .. }
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Defer(_)
        | PirStmt::Yield(_)
        | PirStmt::MemLimit { .. }
        | PirStmt::Return(_)
        | PirStmt::Print(_)
        | PirStmt::Assert { .. }
        | PirStmt::Exit(_)
        | PirStmt::Expr(_) => false,
    }
}

#[cfg(test)]
#[path = "hygiene_tests.rs"]
mod tests;
