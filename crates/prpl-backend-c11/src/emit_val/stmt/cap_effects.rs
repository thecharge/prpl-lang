//! Permit parallel reads of captured vectors, never mutable handles or side effects.
use super::{BTreeSet, PirExpr, PirStmt, Ty, ValEmitter};
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};

struct ScalarBody<'a> {
    locals: BTreeSet<String>,
    functions: &'a BTreeSet<String>,
}
impl Visitor for ScalarBody<'_> {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            PirStmt::Let { name, .. } => {
                self.locals.insert(name.clone());
                walk_stmt(self, stmt)
            }
            PirStmt::Assign { name, .. } if self.locals.contains(name) => walk_stmt(self, stmt),
            PirStmt::If { .. }
            | PirStmt::ForRange { .. }
            | PirStmt::Return(_)
            | PirStmt::Assert { .. }
            | PirStmt::Expr(_) => walk_stmt(self, stmt),
            _ => Err(()),
        }
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Call { callee, .. }
                if !self.functions.contains(callee)
                    && matches!(
                        callee.as_str(),
                        "sqrt" | "abs" | "dot_i8" | "norm2_i8" | "float" | "int" | "sleep"
                    ) => {}
            PirExpr::Var(..)
            | PirExpr::Index { .. }
            | PirExpr::Binary { .. }
            | PirExpr::Unary { .. }
            | PirExpr::ListLen(_)
            | PirExpr::Field { .. }
            | PirExpr::FieldExpr { .. }
            | PirExpr::Int(_)
            | PirExpr::Text(_)
            | PirExpr::Bool(_)
            | PirExpr::Float(_) => {}
            _ => return Err(()),
        }
        walk_expr(self, expr)
    }
}

impl ValEmitter<'_> {
    fn scalar_body(&self) -> ScalarBody<'_> {
        ScalarBody {
            locals: BTreeSet::new(),
            functions: &self.fn_names,
        }
    }

    pub(super) fn scalar_yield(&self, expr: &PirExpr) -> bool {
        super::super::helpers::expr_is_pure_scalar(expr) && self.scalar_body().expr(expr).is_ok()
    }

    pub(super) fn collect_cap_vars(
        prefix: &[PirStmt],
        yield_expr: Option<&PirExpr>,
        var: &str,
        out: &mut BTreeSet<String>,
    ) {
        struct VarFinder<'a>(&'a mut BTreeSet<String>);
        impl Visitor for VarFinder<'_> {
            type Break = ();
            fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
                match expr {
                    PirExpr::Var(n, _) | PirExpr::Field { base: n, .. } | PirExpr::ListLen(n) => {
                        self.0.insert(n.clone());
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
                    | PirExpr::Lambda { .. }
                    | PirExpr::Spread(_)
                    | PirExpr::ForExpr(_, _) => {}
                }
                walk_expr(self, expr)
            }
        }
        let mut finder = VarFinder(out);
        let _ = finder.block(prefix);
        if let Some(expr) = yield_expr {
            let _ = finder.expr(expr);
        }
        out.remove(var);
    }

    pub(super) fn parallel_cap_body<'a>(
        &self,
        body: &'a [PirStmt],
        has_target: bool,
    ) -> Option<(&'a [PirStmt], Option<&'a PirExpr>)> {
        if has_target {
            let (PirStmt::Yield(yield_expr), prefix) = body.split_last()? else {
                return None;
            };
            (self.scalar_body().block(prefix).is_ok() && self.is_parallel_safe_yield(yield_expr))
                .then_some((prefix, Some(yield_expr)))
        } else {
            (!body.is_empty() && self.scalar_body().block(body).is_ok()).then_some((body, None))
        }
    }

    pub(super) fn scalar_kernel(&self, name: &str, args: &[PirExpr]) -> bool {
        let Some(f) = self.module.functions.iter().find(|f| f.name == name) else {
            return false;
        };
        matches!(f.ret, Ty::Int | Ty::Float | Ty::Bool)
            && !f.mut_params.contains(&true)
            && !f.is_checkpoint
            && !f.is_generator
            && f.span_name.is_none()
            && f.stage_name.is_none()
            && args.len() == f.params.len()
            && args.iter().all(|arg| self.scalar_body().expr(arg).is_ok())
            && (self.scalar_body().block(&f.body).is_ok() || self.independent_call(name, args))
    }
}
