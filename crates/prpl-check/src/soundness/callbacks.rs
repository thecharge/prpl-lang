//! Resolve function values and check lambdas with their lexical bindings.
use super::types::{substitute_sound_ty, unify_generic};
use super::{EvalScope, LocalBindings, SoundTy, SoundnessCtx};
use prpl_syntax::ast::{Expr, LambdaBody, Pattern, TypeExpr};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// A short function without an annotation can be called at different input
/// types. Check each specialization once, in the scope where it was defined.
pub(super) struct Closure {
    params: Vec<(Pattern, Option<TypeExpr>)>,
    body: LambdaBody,
    lexical: LocalBindings,
    checked: RefCell<Vec<(Vec<SoundTy>, SoundTy)>>,
}

fn deferred_body(expr: &Expr, env: &LocalBindings) -> bool {
    matches!(expr, Expr::Lambda { .. })
        || matches!(expr, Expr::Ident { name, .. } if env.closures.contains_key(name))
}

impl Closure {
    pub(super) fn capture(value: &Expr, env: &LocalBindings) -> Option<Rc<Self>> {
        match value {
            Expr::Ident { name, .. } => env.closures.get(name).cloned(),
            Expr::Lambda { params, body, .. } if params.iter().any(|(_, ty)| ty.is_none()) => {
                Some(Rc::new(Self {
                    params: params.clone(),
                    body: body.clone(),
                    lexical: env.clone(),
                    checked: RefCell::default(),
                }))
            }
            _ => None,
        }
    }

    fn specialize(
        &self,
        ctx: &mut SoundnessCtx<'_>,
        inputs: &[SoundTy],
        scope: EvalScope<'_>,
    ) -> SoundTy {
        if let Some((_, ty)) = self
            .checked
            .borrow()
            .iter()
            .find(|(args, _)| args == inputs)
        {
            return ty.clone();
        }
        let value = ctx.check_lambda_body(&self.params, &self.body, inputs, &self.lexical, scope);
        self.checked
            .borrow_mut()
            .push((inputs.to_vec(), value.clone()));
        value
    }
}

impl SoundnessCtx<'_> {
    pub(super) fn function_value(&mut self, name: &str, line: usize) -> SoundTy {
        let Some([(inputs, output)]) = self.fn_sigs.get(name).map(Vec::as_slice) else {
            return SoundTy::Unknown;
        };
        // The fn(A): B type cannot express caller write-back or rest packing.
        if inputs.iter().any(|(is_mut, _)| *is_mut)
            || self.fn_decls[name][0].params.iter().any(|p| p.is_rest)
        {
            self.diags
                .push(prpl_diag::expressions::callback_mode(self.file, line, name));
            return SoundTy::Unknown;
        }
        let result = if self.fn_decls[name][0]
            .ret
            .as_ref()
            .is_some_and(|r| r.is_yield)
        {
            SoundTy::List(Box::new(output.clone()))
        } else {
            output.clone()
        };
        SoundTy::Callback(
            inputs.iter().map(|(_, ty)| ty.clone()).collect(),
            Box::new(result),
        )
    }

    pub(super) fn infer_expected(
        &mut self,
        expr: &Expr,
        expected: Option<&SoundTy>,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        if let Some(SoundTy::Callback(inputs, _)) = expected {
            match expr {
                Expr::Lambda { params, body, .. } => {
                    return self.check_lambda_body(params, body, inputs, env, scope);
                }
                Expr::Ident { name, .. } if let Some(f) = env.closures.get(name) => {
                    return f.specialize(self, inputs, scope);
                }
                Expr::Int { .. }
                | Expr::WideInt { .. }
                | Expr::Float { .. }
                | Expr::Decimal { .. }
                | Expr::Bool { .. }
                | Expr::Null { .. }
                | Expr::Str { .. }
                | Expr::Ident { .. }
                | Expr::List { .. }
                | Expr::Record { .. }
                | Expr::Unary { .. }
                | Expr::Binary { .. }
                | Expr::Ternary { .. }
                | Expr::Range { .. }
                | Expr::As { .. }
                | Expr::Is { .. }
                | Expr::Or { .. }
                | Expr::Pipe { .. }
                | Expr::Call { .. }
                | Expr::Field { .. }
                | Expr::Index { .. }
                | Expr::For { .. } => {}
            }
        }
        if matches!(
            expected,
            Some(SoundTy::List(el) | SoundTy::Array(el, _)) if matches!(el.as_ref(), SoundTy::Any)
        ) {
            let mixed_scope = EvalScope {
                allow_mixed_list: true,
                ..scope
            };
            return self.infer_expr(expr, env, mixed_scope);
        }
        self.infer_expr(expr, env, scope)
    }

    pub(super) fn infer_arguments(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> Vec<SoundTy> {
        let params = match callee {
            Expr::Ident { name, .. } => match env.get(name) {
                Some(SoundTy::Callback(inputs, _)) => inputs.clone(),
                None if let Some([(params, _)]) = self.fn_sigs.get(name).map(Vec::as_slice) => {
                    params.iter().map(|(_, ty)| ty.clone()).collect()
                }
                _ => vec![],
            },
            _ => vec![],
        };
        let kernel = self.kernel_slot(callee, env);
        let mut subst = BTreeMap::new();
        let mut deferred = Vec::new();
        let mut types = Vec::with_capacity(args.len());
        for (index, (spread, value)) in args.iter().enumerate() {
            if kernel == Some(index)
                && !*spread
                && let Expr::Ident { name, .. } = value
                && !env.contains_key(name)
                && self.fn_decls.contains_key(name)
            {
                types.push(SoundTy::Unknown);
                continue;
            }
            // Only function literals and immutable closure names are inert.
            // Check those bodies after later arguments have constrained T.
            let param = params.get(index).filter(|_| !*spread);
            if let Some(expected @ SoundTy::Callback(..)) = param
                && deferred_body(value, env)
            {
                deferred.push((index, expected, value));
                types.push(SoundTy::Unknown);
                continue;
            }
            let actual = self.infer_expected(value, param, env, scope);
            if let Some(param) = param {
                unify_generic(param, &actual, &mut subst);
            }
            types.push(actual);
        }
        for (index, param, value) in deferred {
            let expected = substitute_sound_ty(param, &subst);
            types[index] = self.infer_expected(value, Some(&expected), env, scope);
            unify_generic(param, &types[index], &mut subst);
        }
        types
    }

    pub(super) fn invoke_value(
        &mut self,
        name: &str,
        callee: &SoundTy,
        args: &[(bool, Expr)],
        types: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        if let SoundTy::Callback(params, ret) = callee {
            if args.iter().any(|(spread, _)| *spread) {
                self.diags
                    .push(prpl_diag::soundness::fixed_spread(self.file, line));
            } else if self.check_fixed_arity(name, params.len(), args, line) {
                for ((expected, actual), (_, arg)) in params.iter().zip(types).zip(args) {
                    if super::stmt::computed_integer(
                        arg,
                        actual,
                        expected,
                        prpl_syntax::ast::AssignOp::Set,
                    ) {
                        continue;
                    }
                    let value = super::indexed::contextual(arg, actual, expected);
                    self.check_argument_type(name, line, &value, expected, false);
                }
            }
            return *ret.clone();
        }
        if !matches!(callee, SoundTy::Unknown | SoundTy::Generic(_)) {
            self.diags
                .push(prpl_diag::expressions::not_callable(self.file, line, name));
        }
        SoundTy::Unknown
    }

    pub(super) fn local_call(
        &mut self,
        name: &str,
        args: &[(bool, Expr)],
        types: &[SoundTy],
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> Option<SoundTy> {
        let mut callee = env.get(name)?.clone();
        if let Some(f) = env.closures.get(name)
            && f.params.len() == types.len()
            && !args.iter().any(|(spread, _)| *spread)
        {
            callee = f.specialize(self, types, scope);
        }
        Some(self.invoke_value(name, &callee, args, types, line))
    }
}
