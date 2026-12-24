//! Fuse a side-effect-free integer reduction only after proving the live operands safe.
use super::{AssignOp, PirExpr, PirStmt, ValEmitter};
use prpl_syntax::ast::BinOp;

fn indexed<'a>(expr: &'a PirExpr, counter: &str) -> Option<&'a str> {
    let target = match expr {
        PirExpr::Call { callee, args, .. } if callee == "float" && args.len() == 1 => &args[0],
        _ => expr,
    };
    let PirExpr::Index { base, index, .. } = target else {
        return None;
    };
    let PirExpr::Var(list, _) = base.as_ref() else {
        return None;
    };
    let PirExpr::Var(index, _) = index.as_ref() else {
        return None;
    };
    (index == counter && list != counter).then_some(list)
}

impl ValEmitter<'_> {
    pub(super) fn packed_reduction(
        &self,
        counter: &str,
        body: &[PirStmt],
        end: &str,
    ) -> Option<String> {
        let (first, rest) = body.split_first()?;
        let (name, lhs, rhs) = self.product_terms(counter, first)?;
        if let [second] = rest {
            let (other, shared, extra) = self.product_terms(counter, second)?;
            if lhs != shared
                || name == other
                || [lhs, rhs, extra].iter().any(|v| *v == name || *v == other)
            {
                return None;
            }
            let [out_x, out_y, left, right, third] =
                [name, other, lhs, rhs, extra].map(|val| self.var_ref(val));
            return Some(format!(
                "pv_try_packed_pair(&{out_x}, &{out_y}, {left}, {right}, {third}, {end})"
            ));
        }
        if !rest.is_empty() {
            return None;
        }
        let (left, right, total) = (self.var_ref(lhs), self.var_ref(rhs), self.var_ref(name));
        Some(format!(
            "pv_try_packed_sum(&{total}, {left}, {right}, {end})"
        ))
    }

    fn product_terms<'b>(
        &self,
        counter: &str,
        statement: &'b PirStmt,
    ) -> Option<(&'b str, &'b str, &'b str)> {
        let PirStmt::Assign {
            name,
            op: AssignOp::Add,
            value:
                PirExpr::Binary {
                    op: BinOp::Mul,
                    left,
                    right,
                    ..
                },
            ..
        } = statement
        else {
            return None;
        };
        let a = indexed(left, counter)?;
        let b = indexed(right, counter)?;
        if name == counter
            || self.cleanup_vars.contains(name)
            || self.mut_ref_vars.contains(name)
            || a == name
            || b == name
            || ![a, b, name].iter().all(|v| self.is_any_local(v))
        {
            return None;
        }
        Some((name, a, b))
    }
}
