//! A fresh file cursor owns its window until the next iteration.
//! Allow only synchronous observations and copies. Escaping text needs ownership.
use prpl_pir::{
    PirExpr, PirStmt,
    visit::{self, Visitor},
};

pub(super) fn borrows_window(iter: &PirExpr, names: &[String], body: &[PirStmt]) -> bool {
    let [name] = names else { return false };
    let source = match iter {
        PirExpr::OrElse { left, .. } => left.as_ref(),
        other => other,
    };
    matches!(source, PirExpr::Call {callee, ..} if callee == "read_chunks")
        && body.iter().all(|stmt| Observer(name).stmt(stmt).is_ok())
}

struct Observer<'a>(&'a str);

impl Visitor for Observer<'_> {
    type Break = ();

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Var(name, _) if name == self.0 => Err(()),
            PirExpr::Lambda { .. } => Err(()),
            PirExpr::FieldExpr { base, field, .. } if field == "len" && self.input(base) => Ok(()),
            PirExpr::MethodCall {
                receiver,
                method,
                args,
                ..
            } => self.method_call(expr, receiver, method, args),
            _ => visit::walk_expr(self, expr),
        }
    }
}

impl Observer<'_> {
    fn method_call(
        &mut self,
        expr: &PirExpr,
        receiver: &PirExpr,
        method: &str,
        args: &[PirExpr],
    ) -> Result<(), ()> {
        if self.input(receiver) && matches!(method, "trim" | "ends_with") {
            return args.iter().try_for_each(|arg| self.expr(arg));
        }
        if method == "limit" && matches!(receiver, PirExpr::Var(module, _) if module == "mem") {
            let [budget, PirExpr::Lambda { body, .. }] = args else {
                return Err(());
            };
            self.expr(budget)?;
            return body.iter().try_for_each(|stmt| self.stmt(stmt));
        }
        visit::walk_expr(self, expr)
    }

    fn input(&self, expr: &PirExpr) -> bool {
        matches!(expr, PirExpr::Var(name, _) if name == self.0)
    }
}
