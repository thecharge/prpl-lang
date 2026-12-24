//! Positional parameter binding and declaration-site default checks.
use super::stmt::{BindingSite, computed_integer};
use super::types::lower_sound_ty_ctx;
use super::{EvalScope, LocalBindings, SoundTy, SoundnessCtx};
use prpl_syntax::ast::{AssignOp, Expr, FnDecl, Param, Pattern};
use std::collections::BTreeSet;

impl SoundnessCtx<'_> {
    pub(super) fn parameter_type(&self, param: &Param, vars: &BTreeSet<String>) -> SoundTy {
        let ty = lower_sound_ty_ctx(&param.ty, &self.enums, &self.records, vars);
        if param.optional && !matches!(ty, SoundTy::Optional(_)) {
            SoundTy::Optional(Box::new(ty))
        } else {
            ty
        }
    }

    pub(super) fn check_parameters(
        &mut self,
        fd: &FnDecl,
        vars: &BTreeSet<String>,
        env: &mut LocalBindings,
    ) {
        let mut tail = false;
        for (index, p) in fd.params.iter().enumerate() {
            if p.is_mut && fd.ret.as_ref().is_some_and(|ret| ret.is_yield) {
                self.diags
                    .push(prpl_diag::soundness::mutable_generator(self.file, p.line));
            }
            let ty = self.parameter_type(p, vars);
            let omittable = p.optional || p.default.is_some();
            if p.is_rest {
                if index + 1 != fd.params.len() || omittable || !matches!(ty, SoundTy::List(_)) {
                    self.diags
                        .push(prpl_diag::soundness::rest_parameter(self.file, p.line));
                }
            } else if tail && !omittable {
                self.diags
                    .push(prpl_diag::soundness::parameter_order(self.file, p.line));
            }
            tail |= omittable;
            self.bind_parameter(p, ty, env);
        }
    }

    fn bind_parameter(&mut self, p: &Param, ty: SoundTy, env: &mut LocalBindings) {
        let limits = self
            .parameter_bounds(p)
            .map(|(name, limits)| (name.to_owned(), limits.clone()));
        if let Some(value) = &p.default {
            let actual = self.infer_expected(value, Some(&ty), env, EvalScope::new(false));
            if limits.is_none() || !computed_integer(value, &actual, &ty, AssignOp::Set) {
                self.check_declared_type(false, value, &actual, &ty, p.line, BindingSite::Default);
            }
        }
        if let Some((name, limits)) = limits {
            env.insert_bounded(name, ty, &limits);
        } else {
            super::patterns::bind_pattern(env, &p.pat, ty);
        }
        if p.is_mut {
            if p.optional
                || p.default.is_some()
                || !matches!(&p.pat, Pattern::Ident(name) if name != "_")
            {
                self.diags.push(prpl_diag::soundness::mutable_argument(
                    self.file, p.line, false,
                ));
            }
            env.make_writable(&p.pat);
        }
    }

    fn parameter_bounds<'b>(
        &'b self,
        p: &'b Param,
    ) -> Option<(&'b str, &'b prpl_syntax::ast::TypeExpr)> {
        let lookup = |n: &str| self.declarations.get(n).copied();
        prpl_syntax::aliases::parameter_limits(p, lookup)
            .or_else(|| prpl_syntax::aliases::optional_parameter_limits(p, lookup))
    }

    pub(super) fn check_argument_modes(
        &mut self,
        params: &[Param],
        args: &[(bool, Expr)],
        env: &LocalBindings,
        line: usize,
    ) {
        let mut writes = BTreeSet::new();
        for (index, (_, arg)) in args.iter().enumerate() {
            if let Some(parameter) = params.get(index).filter(|p| p.is_mut) {
                if !matches!(arg, Expr::Ident { name, .. } if env.writable.contains(name)) {
                    self.diags.push(
                        prpl_diag::soundness::mutable_argument(self.file, line, false)
                            .with_span(arg.name_span()),
                    );
                }
                if let Expr::Ident { name, .. } = arg
                    && !prpl_syntax::aliases::same_text_limits(
                        env.limits(name),
                        self.parameter_bounds(parameter).map(|(_, ty)| ty),
                    )
                {
                    self.diags.push(
                        prpl_diag::soundness::mutable_text_range(self.file, line)
                            .with_span(arg.name_span()),
                    );
                }
                if let Expr::Ident { name, line, .. } = arg
                    && !writes.insert(name)
                {
                    self.diags.push(
                        prpl_diag::soundness::repeated_mutable_argument(self.file, *line, name)
                            .with_span(arg.name_span()),
                    );
                }
                env.present.write(arg);
            } else if let Expr::Ident {
                mut_arg: true,
                line,
                ..
            } = arg
            {
                self.diags.push(
                    prpl_diag::soundness::mutable_argument(self.file, *line, true)
                        .with_span(arg.name_span()),
                );
            }
        }
    }
}

impl LocalBindings {
    pub(super) fn make_writable(&mut self, pat: &Pattern) {
        let mut names = Vec::new();
        prpl_syntax::bindings::collect_pattern_names(pat, &mut names);
        self.writable.extend(names);
    }
}
