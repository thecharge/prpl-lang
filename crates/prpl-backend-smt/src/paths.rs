//! A path cut by a loop bound has no result for later expressions to consume.
use crate::lower_expr::{eval_expr, smt_and, smt_implies, smt_not, sym_val_as_bool};
use crate::lower_pir::{ReturnState, SmtCtx, SymVal};
use crate::smtlib::SmtSort;
use prpl_pir::PirExpr;
use std::collections::BTreeMap;

impl SmtCtx<'_> {
    pub(crate) fn live(&self, pc: &str) -> String {
        self.completed
            .as_ref()
            .map_or_else(|| pc.to_owned(), |done| smt_and(pc, done))
    }

    pub(crate) fn active(&self, pc: &str, ret: &ReturnState) -> String {
        let path = self.live(pc);
        ret.returned
            .as_ref()
            .map_or_else(|| path.clone(), |flag| smt_and(&path, &smt_not(flag)))
    }

    /// Keep a symbolic completion predicate. Earlier assertions retain their original
    /// path, including any reached before this loop exhausted its bound.
    pub(crate) fn finish_loop(&mut self, pc: &str, ret: &ReturnState, more: &str) {
        let continuing = smt_and(&self.active(pc, ret), more);
        let done = self.live(&smt_not(&continuing));
        self.completed = Some(self.def_tmp(SmtSort::Bool, &done));
    }

    pub(crate) fn exec_assert(&mut self, expr: &PirExpr, env: &BTreeMap<String, SymVal>, pc: &str) {
        let cond = sym_val_as_bool(&eval_expr(self, expr, env, pc));
        let path = self.live(pc);
        self.assertions.push(smt_implies(&path, &cond));
        self.assertion_paths.push(path);
        self.obligation_count += 1;
    }

    pub(crate) fn locate_unsupported(&mut self, line: usize) {
        if line != 0 && self.unsupported.is_some() {
            self.unsupported_line.get_or_insert(line);
        }
    }

    pub(crate) fn locate_expr(&mut self, expr: &PirExpr) {
        match expr {
            PirExpr::Call { line, .. }
            | PirExpr::Binary { line, .. }
            | PirExpr::Unary { line, .. }
            | PirExpr::FieldExpr { line, .. }
            | PirExpr::Range { line, .. }
            | PirExpr::MethodCall { line, .. }
            | PirExpr::Index { line, .. }
            | PirExpr::Slice { line, .. }
            | PirExpr::CheckContract { line, .. }
            | PirExpr::CheckRecord { line, .. }
            | PirExpr::Word { line, .. }
            | PirExpr::CheckRange { line, .. } => self.locate_unsupported(*line),
            PirExpr::Int(_)
            | PirExpr::Float(_)
            | PirExpr::Decimal(_)
            | PirExpr::Bool(_)
            | PirExpr::Null
            | PirExpr::Text(_)
            | PirExpr::Format(_)
            | PirExpr::Var(_, _)
            | PirExpr::List { .. }
            | PirExpr::RecordLit { .. }
            | PirExpr::Ternary { .. }
            | PirExpr::Field { .. }
            | PirExpr::ListLen(_)
            | PirExpr::IndirectCall { .. }
            | PirExpr::As { .. }
            | PirExpr::Quantity { .. }
            | PirExpr::Is { .. }
            | PirExpr::OrElse { .. }
            | PirExpr::Lambda { .. }
            | PirExpr::Spread(_)
            | PirExpr::ForExpr(_, _) => {}
        }
    }
}
