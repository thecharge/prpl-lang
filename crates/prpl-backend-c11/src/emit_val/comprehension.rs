//! Collection construction in a for expression. Keep the allocation site through
//! direct range construction, nested loops, and the general yield path.
use super::ValEmitter;
use prpl_pir::{PirExpr, PirStmt};
use std::fmt::Write as _;

impl ValEmitter<'_> {
    pub(super) fn emit_for_expr(
        &mut self,
        out: &mut String,
        pad: &str,
        stmt: &PirStmt,
        line: usize,
    ) -> String {
        let saved = self.fresh("source");
        let _ = writeln!(out, "{pad}int {saved} = prpl_allocation_site({line});");
        let value = self.emit_collection_body(out, pad, stmt);
        let _ = writeln!(out, "{pad}prpl_allocation_site({saved});");
        value
    }

    fn emit_collection_body(&mut self, out: &mut String, pad: &str, stmt: &PirStmt) -> String {
        if let PirStmt::ForRange {
            start: PirExpr::Int(0),
            end,
            inclusive: false,
            body,
            ..
        } = stmt
            && matches!(body.as_slice(), [PirStmt::Yield(PirExpr::Bool(false))])
        {
            let to = self.emit_expr(out, end, pad);
            let result = self.fresh("marks");
            let _ = writeln!(
                out,
                "{pad}prpl_val_t {result} = pv_false_range(({to}).as.i);"
            );
            return result;
        }
        if let PirStmt::ForRange {
            var,
            start,
            end,
            inclusive: false,
            body,
        } = stmt
            && let [PirStmt::Yield(PirExpr::Var(item, _))] = body.as_slice()
            && item == var
        {
            let start_expr = self.emit_expr(out, start, pad);
            let from = self.fresh("from");
            let _ = writeln!(out, "{pad}int64_t {from} = ({start_expr}).as.i;");
            let to = self.emit_expr(out, end, pad);
            let range = self.fresh("range");
            let _ = writeln!(
                out,
                "{pad}prpl_val_t {range} = pv_int_range({from}, ({to}).as.i);"
            );
            return range;
        }
        let res = self.fresh("fres");
        let _ = writeln!(out, "{pad}prpl_val_t {res} = pv_list_new();");
        let prev = self.yield_target.replace(res.clone());
        let prev_base =
            std::mem::replace(&mut self.yield_scope_base, self.active_loop_scopes.len());
        let indent = pad.len() / 4;
        self.emit_stmt(out, stmt, indent, true);
        self.yield_target = prev;
        self.yield_scope_base = prev_base;
        let _ = writeln!(out, "{pad}pv_finish_comprehension({res});");
        res
    }
}
