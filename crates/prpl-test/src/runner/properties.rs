//! Assign an input position to each `any()` after source checks. The positions
//! are static so skipping a branch cannot change another binding's witness.

use prpl_diag::testing;
use prpl_syntax::ast::{Expr, Item, Pattern, RecordFieldInit, Stmt, TestDecl, TypeExpr};
use prpl_syntax::visitor::rewrite::{AstVisitorMut, walk_expr, walk_stmt};
use prpl_vm::eval::PropertyInputs;
use prpl_vm::{VmConfig, show_value};

#[derive(Default)]
pub(super) struct Inputs(Vec<(String, Option<TypeExpr>)>);

impl Inputs {
    pub(super) fn prepare(test: &TestDecl) -> (Self, Option<TestDecl>) {
        let mut inputs = Self::default();
        let mut indexed = test.clone();
        inputs.visit_block(&mut indexed.body);
        let prepared = (!inputs.0.is_empty()).then_some(indexed);
        (inputs, prepared)
    }

    fn bind(&mut self, expr: &mut Expr, pat: Option<&Pattern>, ty: Option<&TypeExpr>) -> bool {
        let Expr::Call { callee, args, line } = expr else {
            return false;
        };
        if !args.is_empty() || !matches!(callee.as_ref(), Expr::Ident{name,..} if name == "any") {
            return false;
        }
        let name = match pat {
            Some(Pattern::Ident(name)) => name.clone(),
            _ => format!("any#{}", self.0.len() + 1),
        };
        let index = i64::try_from(self.0.len()).expect("source fits in memory");
        self.0.push((name, ty.cloned()));
        args.push((
            false,
            Expr::Int {
                unsigned_pattern: false,
                value: index,
                unit: None,
                line: *line,
            },
        ));
        true
    }

    pub(super) fn draw(&self, declarations: &[Item], config: &mut VmConfig) -> Result<(), String> {
        if self.0.is_empty() {
            return Ok(());
        }
        let mut isolated = config.clone();
        isolated.forbid_io = true;
        isolated.sandbox_fs = true;
        let mut generator = PropertyInputs::new(&isolated, declarations);
        for (name, ty) in &self.0 {
            let Some(input) = generator.sample(ty.as_ref()) else {
                return Err(testing::generation_failure(name, config.seed));
            };
            config.test_inputs.push(input);
        }
        Ok(())
    }

    pub(super) fn explain(&self, config: &VmConfig, error: &mut Option<String>) {
        if let Some(message) = error
            && !config.test_inputs.is_empty()
        {
            let values = self
                .0
                .iter()
                .zip(&config.test_inputs)
                .map(|((name, _), v)| format!("{name} = {}", show_value(v)))
                .collect::<Vec<_>>()
                .join(", ");
            *message = testing::property_failure(message, config.seed, &values);
        }
    }
}

impl AstVisitorMut for Inputs {
    fn visit_stmt(&mut self, stmt: &mut Stmt) {
        if let Stmt::Let { pat, ty, value, .. } = stmt {
            if self.bind(value, Some(pat), ty.as_ref()) {
                return;
            }
            if let Expr::Record { fields, .. } = value {
                for field in fields {
                    match field {
                        RecordFieldInit::Spread(expr) => {
                            if !self.bind(expr, Some(pat), ty.as_ref()) {
                                self.visit_expr(expr);
                            }
                        }
                        RecordFieldInit::Field { value, .. } => self.visit_expr(value),
                    }
                }
                return;
            }
        }
        walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &mut Expr) {
        if !self.bind(expr, None, None) {
            walk_expr(self, expr);
        }
    }
}
