//! Fuse adjacent byte products only when every operand is already a local value.
use super::{PirExpr, PirStmt, ValEmitter};
use std::fmt::Write as _;

struct Product<'a> {
    output: &'a str,
    query: &'a str,
    row: &'a str,
    call: &'a PirExpr,
}

fn product(stmt: &PirStmt) -> Option<Product<'_>> {
    let PirStmt::Let { name, value, .. } = stmt else {
        return None;
    };
    let PirExpr::Call { callee, args, .. } = value else {
        return None;
    };
    let [PirExpr::Var(query, _), PirExpr::Var(row, _)] = args.as_slice() else {
        return None;
    };
    (callee == "dot_i8").then_some(Product {
        output: name,
        query,
        row,
        call: value,
    })
}

impl ValEmitter<'_> {
    fn independent_products(&self, x: &Product, y: &Product) -> bool {
        self.frame_prefix.is_none()
            && !self.fn_names.contains("dot_i8")
            && !self.is_any_local("dot_i8")
            && x.query == y.query
            && x.output != y.output
            && [x.output, y.output]
                .iter()
                .all(|name| !self.is_any_local(name) && !self.cleanup_vars.contains(*name))
            && [x.query, x.row, y.row]
                .iter()
                .all(|name| self.is_any_local(name))
    }

    pub(super) fn emit_dot_pair(&mut self, out: &mut String, pad: &str, stmts: &[PirStmt]) -> bool {
        let [first, second, ..] = stmts else {
            return false;
        };
        let (Some(first_prod), Some(second_prod)) = (product(first), product(second)) else {
            return false;
        };
        if !self.independent_products(&first_prod, &second_prod) {
            return false;
        }
        let [query_var, row_a, row_b] =
            [first_prod.query, first_prod.row, second_prod.row].map(|val| self.var_ref(val));
        let [out_a, out_b] = [first_prod.output, second_prod.output].map(|name| {
            self.declare_var(name);
            self.var_ref(name)
        });
        let _ = writeln!(
            out,
            "{pad}prpl_val_t {out_a} = pv_int(0), {out_b} = pv_int(0);"
        );
        let _ = writeln!(
            out,
            "{pad}if (!pv_equal_byte_pair(&{out_a}, &{out_b}, {query_var}, {row_a}, {row_b})) {{"
        );
        let inner = format!("{pad}    ");
        let left = self.emit_expr(out, first_prod.call, &inner);
        let _ = writeln!(out, "{inner}{out_a} = {left};");
        let right = self.emit_expr(out, second_prod.call, &inner);
        let _ = writeln!(out, "{inner}if (!g_prpl_in_fault) {out_b} = {right};");
        let _ = writeln!(out, "{pad}}}");
        true
    }
}
