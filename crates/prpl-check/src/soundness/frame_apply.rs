//! Conservative purity and scalar types for per-cell transforms.
use super::{EvalScope, LocalBindings, SoundTy as Ty, SoundnessCtx};
use prpl_syntax::ast::{Expr, LambdaBody, Pattern, Stmt, StrPart};
use prpl_syntax::visitor::{self, AstVisitor};

fn dtype(expr: &Expr) -> Option<Ty> {
    let Expr::Str { parts, .. } = expr else {
        return None;
    };
    let [StrPart::Literal(name)] = parts.as_slice() else {
        return None;
    };
    match name.as_str() {
        "i32" | "i64" => Some(Ty::Int(None, None)),
        "f64" => Some(Ty::Float(crate::units::UnitDim::default())),
        "text" => Some(Ty::Text),
        "bool" => Some(Ty::Bool),
        _ => None,
    }
}

struct Pure(bool);
impl AstVisitor for Pure {
    fn visit_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let {
                is_mut: false,
                decorators,
                ..
            } if decorators.is_empty() => {}
            Stmt::Return { value: Some(_), .. } | Stmt::If { .. } => {}
            _ => {
                self.0 = false;
                return;
            }
        }
        visitor::walk_stmt(self, stmt);
    }
    fn visit_expr(&mut self, expr: &Expr) {
        if matches!(
            expr,
            Expr::Int { .. }
                | Expr::Float { .. }
                | Expr::Bool { .. }
                | Expr::Str { .. }
                | Expr::Ident { .. }
                | Expr::Unary { .. }
                | Expr::Binary { .. }
                | Expr::Ternary { .. }
                | Expr::As { .. }
        ) {
            visitor::walk_expr(self, expr);
        } else {
            self.0 = false;
        }
    }
}

fn applies(callee: &Expr) -> bool {
    matches!(callee,Expr::Field{field,value,..} if field=="apply" && matches!(value.as_ref(),Expr::Ident{name,..} if name=="frame"))
}

impl SoundnessCtx<'_> {
    fn pure_signature(&self, name: &str) -> Option<Ty> {
        let [function] = self.fn_decls.get(name)?.as_slice() else {
            return None;
        };
        let [(args, result)] = self.fn_sigs.get(name)?.as_slice() else {
            return None;
        };
        let [(false, param)] = args.as_slice() else {
            return None;
        };
        if !function.decorators.is_empty()
            || matches!(param, Ty::Unknown)
            || matches!(result, Ty::Unknown)
        {
            return None;
        }
        let mut pure = Pure(true);
        pure.visit_block(&function.body);
        pure.0
            .then(|| Ty::Callback(vec![param.clone()], Box::new(result.clone())))
    }

    fn scalar_callback(
        &mut self,
        callback: &Expr,
        input: &Ty,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> Option<Ty> {
        if let Expr::Ident { name, .. } = callback
            && env.get(name).is_none()
        {
            return self.pure_signature(name);
        }
        let Expr::Lambda {
            params,
            body: LambdaBody::Expr(value),
            ..
        } = callback
        else {
            return None;
        };
        let [(pattern @ Pattern::Ident(_), annotation)] = params.as_slice() else {
            return None;
        };
        let mut pure = Pure(true);
        pure.visit_expr(value);
        if !pure.0 {
            return None;
        }
        let mut local = env.clone();
        let param = annotation.as_ref().map_or_else(
            || input.clone(),
            |ty| {
                super::types::lower_sound_ty_ctx(
                    ty,
                    &self.enums,
                    &self.records,
                    &std::collections::BTreeSet::new(),
                )
            },
        );
        super::patterns::bind_pattern(&mut local, pattern, param.clone());
        let output = self.infer_expr(value, &local, scope);
        if matches!(output, Ty::Unknown) {
            return None;
        }
        Some(Ty::Callback(vec![param], Box::new(output)))
    }

    pub(super) fn check_frame_apply(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) {
        if !applies(callee) || args.len() != 5 || !self.used_std.contains("frame") {
            return;
        }
        if let (Some(input), Some(output)) = (dtype(&args[2].1), dtype(&args[3].1))
            && let Some(Ty::Callback(params, ret)) =
                self.scalar_callback(&args[4].1, &input, env, scope)
        {
            self.check_argument_type("frame.apply", line, &input, &params[0], false);
            self.check_argument_type("frame.apply", line, &ret, &output, false);
        } else {
            self.diags
                .push(prpl_diag::expressions::frame_callback(self.file, line));
        }
    }
}
