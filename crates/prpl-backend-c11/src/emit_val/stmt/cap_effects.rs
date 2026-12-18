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
            | PirStmt::Assert { .. } => walk_stmt(self, stmt),
            _ => Err(()),
        }
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Call { callee, .. }
                if !self.functions.contains(callee)
                    && matches!(
                        callee.as_str(),
                        "sqrt" | "abs" | "dot_i8" | "norm2_i8" | "float" | "int"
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
