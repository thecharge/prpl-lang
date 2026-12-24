//! Fallible traversal shared by structural verification and backend effect analysis.

use crate::{
    PirExpr, PirIndexItem, PirListPatItem, PirOrAction, PirPattern, PirPrintPart, PirRecPatField,
    PirRecordField, PirStmt,
};

/// Visit PIR in source order. Return an error to stop traversal immediately.
pub trait Visitor {
    /// Error or early termination result.
    type Break;
    /// Inspect an expression and its children.
    fn expr(&mut self, expr: &PirExpr) -> Result<(), Self::Break> {
        walk_expr(self, expr)
    }
    /// Inspect a statement and its children.
    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), Self::Break> {
        walk_stmt(self, stmt)
    }
    /// Visit both operands from left to right.
    fn pair(&mut self, left: &PirExpr, right: &PirExpr) -> Result<(), Self::Break> {
        self.expr(left)?;
        self.expr(right)
    }
    /// Inspect a sequence of statements.
    fn block(&mut self, body: &[PirStmt]) -> Result<(), Self::Break> {
        body.iter().try_for_each(|stmt| self.stmt(stmt))
    }
}

fn parts<V: Visitor + ?Sized>(v: &mut V, values: &[PirPrintPart]) -> Result<(), V::Break> {
    for value in values {
        if let PirPrintPart::Expr(expr, _) = value {
            v.expr(expr)?;
        }
    }
    Ok(())
}

fn pattern<V: Visitor + ?Sized>(v: &mut V, pat: &PirPattern) -> Result<(), V::Break> {
    match pat {
        PirPattern::Ident(_) => {}
        PirPattern::List(items) => {
            for item in items {
                if let PirListPatItem::Item { pat, default } = item {
                    pattern_default(v, pat, default.as_ref())?;
                }
            }
        }
        PirPattern::Record(fields) => {
            for field in fields {
                if let PirRecPatField::Field { pat, default, .. } = field {
                    pattern_default(v, pat, default.as_ref())?;
                }
            }
        }
    }
    Ok(())
}

fn pattern_default<V: Visitor + ?Sized>(
    v: &mut V,
    pat: &PirPattern,
    default: Option<&PirExpr>,
) -> Result<(), V::Break> {
    if let Some(expr) = default {
        v.expr(expr)?;
    }
    pattern(v, pat)
}

/// Visit a statement's operands, nested patterns, and blocks.
pub fn walk_stmt<V: Visitor + ?Sized>(v: &mut V, stmt: &PirStmt) -> Result<(), V::Break> {
    match stmt {
        PirStmt::LetPattern {
            value,
            pattern: pat,
            ..
        } => {
            v.expr(value)?;
            pattern(v, pat)
        }
        PirStmt::Let { value, .. }
        | PirStmt::Assign { value, .. }
        | PirStmt::Defer(value)
        | PirStmt::Yield(value)
        | PirStmt::Return(Some(value))
        | PirStmt::Exit(Some(value))
        | PirStmt::Expr(value) => v.expr(value),
        PirStmt::AssignTarget { target, value, .. } => v.pair(target, value),
        PirStmt::Assert { cond, message, .. } => v.pair(cond, message),
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            v.expr(cond)?;
            then_body
                .iter()
                .chain(else_body)
                .try_for_each(|stmt| v.stmt(stmt))
        }
        PirStmt::ForRange {
            start, end, body, ..
        }
        | PirStmt::CapFor {
            start, end, body, ..
        } => {
            v.pair(start, end)?;
            v.block(body)
        }
        PirStmt::ForEach { iter, body, .. } | PirStmt::While { cond: iter, body } => {
            v.expr(iter)?;
            v.block(body)
        }
        PirStmt::Forever { body }
        | PirStmt::MemLimit { body, .. }
        | PirStmt::ForRecordList { body, .. } => v.block(body),
        PirStmt::Print(values) => parts(v, values),
        PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Return(None)
        | PirStmt::Exit(None)
        | PirStmt::LoadCsv { .. } => Ok(()),
    }
}

fn visit_slice<V: Visitor + ?Sized>(v: &mut V, item: &PirIndexItem) -> Result<(), V::Break> {
    match item {
        PirIndexItem::Single(expr) => v.expr(expr),
        PirIndexItem::Slice {
            start, end, step, ..
        } => [start, end, step]
            .into_iter()
            .filter_map(|bound| bound.as_deref())
            .try_for_each(|expr| v.expr(expr)),
    }
}

/// Visit expression children, including deferred alternatives and closure bodies.
pub fn walk_expr<V: Visitor + ?Sized>(v: &mut V, expr: &PirExpr) -> Result<(), V::Break> {
    match expr {
        PirExpr::Word { operation, .. } => operation.try_for_each(|operand| v.expr(operand)),
        PirExpr::FieldExpr { base, .. }
        | PirExpr::Unary { expr: base, .. }
        | PirExpr::As { expr: base, .. }
        | PirExpr::Is { expr: base, .. }
        | PirExpr::CheckContract { expr: base, .. }
        | PirExpr::CheckRecord { expr: base, .. }
        | PirExpr::CheckRange { expr: base, .. }
        | PirExpr::Spread(base) => v.expr(base),
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => [cond.as_ref(), then_expr.as_ref(), else_expr.as_ref()]
            .into_iter()
            .try_for_each(|e| v.expr(e)),
        PirExpr::Range { start, end, .. }
        | PirExpr::Binary {
            left: start,
            right: end,
            ..
        }
        | PirExpr::Index {
            base: start,
            index: end,
            ..
        } => v.pair(start, end),
        PirExpr::List { items, .. } => items.iter().try_for_each(|(_, expr)| v.expr(expr)),
        PirExpr::RecordLit { fields, .. } => visit_record_lit(v, fields),
        PirExpr::Format(values) => parts(v, values),
        PirExpr::Call { args, .. } => args.iter().try_for_each(|expr| v.expr(expr)),
        PirExpr::MethodCall { receiver, args, .. }
        | PirExpr::IndirectCall {
            callee: receiver,
            args,
            ..
        } => std::iter::once(receiver.as_ref())
            .chain(args)
            .try_for_each(|expr| v.expr(expr)),
        PirExpr::Slice { base, items, .. } => visit_slice_expr(v, base, items),
        PirExpr::OrElse {
            left,
            fallback,
            action,
            ..
        } => visit_or_else(v, left, fallback, action),
        PirExpr::Lambda { body, .. } => v.block(body),
        PirExpr::ForExpr(stmt, _) => v.stmt(stmt),
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Decimal(_)
        | PirExpr::Quantity { .. }
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Text(_)
        | PirExpr::Var(..)
        | PirExpr::Field { .. }
        | PirExpr::ListLen(_) => Ok(()),
    }
}

fn visit_record_lit<V: Visitor + ?Sized>(
    v: &mut V,
    fields: &[PirRecordField],
) -> Result<(), V::Break> {
    fields.iter().try_for_each(|field| {
        let (PirRecordField::Spread(expr) | PirRecordField::Field { value: expr, .. }) = field;
        v.expr(expr)
    })
}

fn visit_slice_expr<V: Visitor + ?Sized>(
    v: &mut V,
    base: &PirExpr,
    items: &[PirIndexItem],
) -> Result<(), V::Break> {
    v.expr(base)?;
    items.iter().try_for_each(|item| visit_slice(v, item))
}

fn visit_or_else<V: Visitor + ?Sized>(
    v: &mut V,
    left: &PirExpr,
    fallback: &PirExpr,
    action: &PirOrAction,
) -> Result<(), V::Break> {
    v.pair(left, fallback)?;
    visit_or_action(v, action)
}

fn visit_or_action<V: Visitor + ?Sized>(v: &mut V, action: &PirOrAction) -> Result<(), V::Break> {
    match action {
        PirOrAction::Return(Some(expr)) | PirOrAction::Exit(Some(expr)) => v.expr(expr),
        PirOrAction::Default
        | PirOrAction::Return(None)
        | PirOrAction::Exit(None)
        | PirOrAction::Skip
        | PirOrAction::Stop => Ok(()),
    }
}
