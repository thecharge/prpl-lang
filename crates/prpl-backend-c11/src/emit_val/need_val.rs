//! Exhaustive PIR analysis deciding whether a function requires the boxed `prpl_val_t` emitter.

use super::helpers;
use prpl_check::Ty;
use prpl_pir::{PirExpr, PirPrintPart, PirStmt};
use prpl_syntax::ast::BinOp;

struct NeedsValueEmitter;

impl prpl_pir::visit::Visitor for NeedsValueEmitter {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            // Even a literal defer needs an unwind frame when a later operation faults.
            PirStmt::Defer(_)
            | PirStmt::LetPattern { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::ForEach { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::MemLimit { .. }
            | PirStmt::Let {
                ty: Ty::Unknown | Ty::List(_) | Ty::Data,
                ..
            } => return Err(()),
            PirStmt::Exit(Some(expr)) if !matches!(expr, PirExpr::Text(_)) => return Err(()),
            PirStmt::Assert { message, .. } if !matches!(message, PirExpr::Text(_)) => {
                return Err(());
            }
            PirStmt::Assign { op, value, ty, .. }
                if op.binary().is_some()
                    && (value.is_text() || matches!(ty, Ty::Text | Ty::Decimal | Ty::List(_))) =>
            {
                return Err(());
            }
            PirStmt::Print(parts)
                if parts.iter().any(|part| {
                    matches!(
                        part,
                        PirPrintPart::Expr(_, Ty::Unknown | Ty::List(_) | Ty::Float)
                    ) || matches!(part, PirPrintPart::Lit(s) if s.contains('\0'))
                }) =>
            {
                return Err(());
            }
            PirStmt::Let { .. }
            | PirStmt::LoadCsv { .. }
            | PirStmt::Assign { .. }
            | PirStmt::If { .. }
            | PirStmt::ForRange { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Yield(_)
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
        prpl_pir::visit::walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        if expr_needs_val(expr) {
            Err(())
        } else {
            Ok(())
        }
    }
}

pub(crate) fn stmts_need_val(stmts: &[PirStmt]) -> bool {
    use prpl_pir::visit::Visitor;
    // The scalar emitter has no fault unwinder. It can replay literal cleanup
    // only when the rest of the outer scope is guaranteed to fall through.
    let first = stmts
        .iter()
        .position(|stmt| matches!(stmt, PirStmt::Defer(_)))
        .unwrap_or(stmts.len());
    let (body, tail) = stmts.split_at(first);
    NeedsValueEmitter.block(body).is_err()
        || tail.iter().any(|stmt| match stmt {
            PirStmt::Defer(expr) => !literal_cleanup(expr),
            PirStmt::Print(parts) => !parts.iter().all(|part| match part {
                PirPrintPart::Lit(s) => !s.contains('\0'),
                PirPrintPart::Expr(expr, _) => matches!(expr, PirExpr::Int(_) | PirExpr::Bool(_)),
            }),
            _ => true,
        })
}

pub(crate) fn literal_cleanup(expr: &PirExpr) -> bool {
    matches!(expr, PirExpr::Call { callee, args, .. }
        if callee == "print" && matches!(args.as_slice(), [PirExpr::Text(s)] if !s.contains('\0')))
}

pub(super) fn expr_needs_val(expr: &PirExpr) -> bool {
    match expr {
        PirExpr::Text(s) => s.contains('\0'),
        PirExpr::Null
        | PirExpr::Format(_)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::Range { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::MethodCall { .. }
        | PirExpr::IndirectCall { .. }
        | PirExpr::Slice { .. }
        | PirExpr::As { .. }
        | PirExpr::Decimal(_)
        | PirExpr::Quantity { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::CheckRange { .. }
        | PirExpr::Word { .. }
        | PirExpr::Is { .. }
        | PirExpr::OrElse { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::Spread(_)
        | PirExpr::ForExpr(..)
        | PirExpr::Index { .. } => true,
        PirExpr::Call { callee, args, .. } => {
            matches!(
                callee.as_str(),
                "sizeof"
                    | "offsetof"
                    | prpl_check::test_tiers::IO_GUARD
                    | prpl_syntax::coverage::HIT
            ) || (helpers::is_known_c11_builtin(callee)
                && !matches!(callee.as_str(), "abs" | "div"))
                || args.iter().any(expr_needs_val)
        }
        PirExpr::Unary { expr: inner, .. } => expr_needs_val(inner),
        PirExpr::Binary {
            op, left, right, ..
        } => {
            *op == BinOp::Pow
                || left.is_text()
                || right.is_text()
                || expr_needs_val(left)
                || expr_needs_val(right)
        }
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Bool(_)
        | PirExpr::Var(_, _)
        | PirExpr::Ternary { .. }
        | PirExpr::Field { .. }
        | PirExpr::ListLen(_) => false,
    }
}
