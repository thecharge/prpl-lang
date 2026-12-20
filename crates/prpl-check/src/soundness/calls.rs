use super::LocalBindings;
use super::types::{
    classify_type_mismatch, describe_sound_ty, is_type_compatible, std_module_has_member,
    substitute_sound_ty, unify_generic,
};
use super::{EvalScope, SoundFnSig, SoundTy, SoundnessCtx};
use crate::units::ArrayShape;
use prpl_syntax::ast::{Expr, FnDecl, Pattern, StrPart, UnaryOp};
use std::collections::BTreeMap;

impl SoundnessCtx<'_> {
    pub(super) fn infer_call(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let arg_tys: Vec<SoundTy> = args
            .iter()
            .map(|(_, a)| self.infer_expr(a, env, scope))
            .collect();
        if let Expr::Field { value, field, .. } = callee {
            return self.infer_field_call(value, field, args, &arg_tys, line);
        }
        let Expr::Ident { name, .. } = callee else {
            return SoundTy::Unknown;
        };
        if !self.fn_sigs.contains_key(name) {
            if let Some(ty) = self.infer_builtin_call(
                name,
                &arg_tys,
                args.get(2).map(|(_, arg)| arg),
                line,
                scope,
            ) {
                return ty;
            }
            if name == "filter"
                && let [(_, _), (_, predicate)] = args
            {
                return self.infer_filter(&arg_tys[0], predicate, line, env, scope);
            }
        }
        self.infer_user_fn_call(name, args, &arg_tys, line, scope)
    }

    fn infer_field_call(
        &mut self,
        value: &Expr,
        field: &str,
        args: &[(bool, Expr)],
        arg_tys: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        let Expr::Ident { name: mod_name, .. } = value else {
            return SoundTy::Unknown;
        };
        if self.used_std.contains(mod_name) && !std_module_has_member(mod_name, field) {
            self.diags.push(prpl_diag::expressions::unknown_std_export(
                self.file, line, mod_name, field,
            ));
            return SoundTy::Unknown;
        }
        if let Some(payload_tys) = self
            .enum_payloads
            .get(&(mod_name.clone(), field.to_owned()))
            .cloned()
        {
            for (exp_ty, arg_ty) in payload_tys.iter().zip(arg_tys.iter()) {
                if !is_type_compatible(arg_ty, exp_ty, false) {
                    self.diags.push(prpl_diag::expressions::payload_type(
                        self.file, line, mod_name, field,
                    ));
                }
            }
            return SoundTy::Enum(mod_name.clone());
        }
        self.infer_stdlib_field_call(mod_name, field, args, arg_tys, line)
    }

    fn infer_stdlib_field_call(
        &mut self,
        mod_name: &str,
        field: &str,
        args: &[(bool, Expr)],
        arg_tys: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        match (mod_name, field) {
            ("data", "parse" | "format") if self.used_std.contains(mod_name) => {
                self.infer_data_codec(field, arg_tys, line)
            }
            ("board", "put") => self.infer_board_put(arg_tys, line),
            ("queue", "pop") => popped_type(arg_tys.first()),
            ("http", "Router" | "route") if self.used_std.contains(mod_name) => {
                self.infer_router(field, args, arg_tys, line)
            }
            ("http", "serve_fixed") if self.used_std.contains(mod_name) => {
                self.infer_fixed_http(arg_tys, line)
            }
            ("http", "get" | "post" | "put" | "delete" | "request" | "serve_tls") => {
                SoundTy::Result(Box::new(SoundTy::Unknown), "HttpError".to_owned())
            }
            ("db", "query" | "query_with" | "listen") => SoundTy::Result(
                Box::new(SoundTy::List(Box::new(SoundTy::Unknown))),
                "DbError".to_owned(),
            ),
            ("db", "exec" | "copy_in" | "notify") => {
                SoundTy::Result(Box::new(SoundTy::Int(None, None)), "DbError".to_owned())
            }
            ("mem", "limit") => {
                if let Some((_, budget_expr)) = args.first() {
                    self.validate_mem_limit_budget(budget_expr, line);
                }
                SoundTy::Result(Box::new(SoundTy::Unknown), "MemoryError".to_owned())
            }
            ("mem", "used" | "peak" | "rss_bytes") | ("text", "byte_at" | "byte_len") => {
                SoundTy::Int(None, None)
            }
            _ => SoundTy::Unknown,
        }
    }

    fn infer_board_put(&mut self, arg_tys: &[SoundTy], line: usize) -> SoundTy {
        if let (Some(SoundTy::MutContainer(k, elem)), Some(val_ty)) =
            (arg_tys.first(), arg_tys.get(2))
            && k == "Board"
            && !is_type_compatible(val_ty, elem, false)
        {
            self.diags
                .push(prpl_diag::expressions::board_element(self.file, line));
        }
        SoundTy::Void
    }

    fn infer_router(
        &mut self,
        field: &str,
        args: &[(bool, Expr)],
        types: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        let handle = SoundTy::MutContainer("Router".into(), Box::new(SoundTy::Void));
        let valid = if field == "Router" {
            valid_route_literals(args)
        } else {
            matches!(types, [ty, m, p]
                if ty == &handle
                    && is_type_compatible(m, &SoundTy::Text, false)
                    && is_type_compatible(p, &SoundTy::Text, false))
        };
        if !valid {
            self.diags
                .push(prpl_diag::expressions::router_arguments(self.file, line));
        }
        if field == "Router" {
            handle
        } else {
            SoundTy::Int(None, None)
        }
    }

    fn infer_fixed_http(&mut self, arg_tys: &[SoundTy], line: usize) -> SoundTy {
        let signature = [SoundTy::Int(None, None), SoundTy::Text, SoundTy::Text];
        if arg_tys.len() != signature.len()
            || !arg_tys
                .iter()
                .zip(&signature)
                .all(|(a, e)| is_type_compatible(a, e, false))
        {
            self.diags
                .push(prpl_diag::expressions::fixed_http_arguments(
                    self.file, line,
                ));
        }
        SoundTy::Result(Box::new(SoundTy::Int(None, None)), "HttpError".to_owned())
    }

    fn infer_data_codec(&mut self, field: &str, arg_tys: &[SoundTy], line: usize) -> SoundTy {
        let input_ok = field == "format"
            || matches!(
                arg_tys.first(),
                Some(SoundTy::Text | SoundTy::Data | SoundTy::Unknown)
            );
        if !input_ok || !matches!(arg_tys, [_, SoundTy::Text | SoundTy::Unknown]) {
            self.diags.push(prpl_diag::expressions::data_arguments(
                self.file, line, field,
            ));
        }
        let output = if field == "format" {
            SoundTy::Text
        } else {
            SoundTy::Data
        };
        SoundTy::Result(Box::new(output), "ValidationError".to_owned())
    }

    fn infer_builtin_call(
        &mut self,
        name: &str,
        arg_tys: &[SoundTy],
        third: Option<&Expr>,
        line: usize,
        scope: EvalScope<'_>,
    ) -> Option<SoundTy> {
        let copy_files = name == "write"
            && matches!(third, Some(Expr::Str { parts, .. })
            if matches!(parts.as_slice(), [StrPart::Literal(mode)] if mode == prpl_constants::ATOMIC_LINES));
        self.check_builtin_parameters(name, arg_tys, line, copy_files);
        if name == "assume" && !scope.proof {
            self.diags
                .push(prpl_diag::expressions::misplaced_assumption(
                    self.file, line,
                ));
            return Some(SoundTy::Unknown);
        }
        if name == "any" && !scope.allow_any {
            self.diags
                .push(prpl_diag::expressions::misplaced_any(self.file, line));
            return Some(SoundTy::Unknown);
        }
        match name {
            "read" => Some(SoundTy::Data),
            "read_lines" | "read_chunks" => Some(SoundTy::List(Box::new(SoundTy::Text))),
            "now_ms" | "now_ns" | "dot_i8" | "norm2_i8" => Some(SoundTy::Int(None, None)),
            "fill" => Some(SoundTy::List(Box::new(
                arg_tys.get(1).cloned().unwrap_or(SoundTy::Int(None, None)),
            ))),
            "matmul" => self.infer_matmul_call(arg_tys, line),
            _ => None,
        }
    }

    fn infer_matmul_call(&mut self, arg_tys: &[SoundTy], line: usize) -> Option<SoundTy> {
        let (Some(SoundTy::Array(el, sa)), Some(SoundTy::Array(_, sb))) =
            (arg_tys.first(), arg_tys.get(1))
        else {
            return None;
        };
        if sa.dims.len() != 2 || sb.dims.len() != 2 {
            return None;
        }
        if sa.dims[1] != sb.dims[0] {
            self.diags
                .push(prpl_diag::expressions::matrix_dimensions(self.file, line));
        }
        Some(SoundTy::Array(
            el.clone(),
            ArrayShape {
                dims: vec![sa.dims[0].clone(), sb.dims[1].clone()],
            },
        ))
    }

    fn infer_user_fn_call(
        &mut self,
        name: &str,
        args: &[(bool, Expr)],
        arg_tys: &[SoundTy],
        line: usize,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let (Some(sigs), Some(decls)) = (
            self.fn_sigs.get(name).cloned(),
            self.fn_decls.get(name).cloned(),
        ) else {
            return SoundTy::Unknown;
        };
        if !self.check_call_arity(name, &decls, args, line) {
            return SoundTy::Unknown;
        }
        let chosen_idx = select_overload_index(&sigs, arg_tys);
        let Some(((params, ret), decl)) = sigs.get(chosen_idx).zip(decls.get(chosen_idx)) else {
            return SoundTy::Unknown;
        };
        let subst = self.check_call_arguments(decl, params, args, arg_tys, line, scope);
        self.instantiate_generic_fn_body(decl, params, ret, &subst, scope.allow_any);
        let result = substitute_sound_ty(ret, &subst);
        if decl.ret.as_ref().is_some_and(|ret| ret.is_yield) {
            SoundTy::List(Box::new(result))
        } else {
            result
        }
    }

    fn check_call_arity(
        &mut self,
        name: &str,
        decls: &[FnDecl],
        args: &[(bool, Expr)],
        line: usize,
    ) -> bool {
        if args.iter().any(|(sp, _)| *sp) {
            return true;
        }
        let arity_ok = decls.iter().any(|d| {
            let min_args = d
                .params
                .iter()
                .filter(|p| p.default.is_none() && !p.optional && !p.is_rest)
                .count();
            let has_rest = d.params.iter().any(|p| p.is_rest);
            args.len() >= min_args && (has_rest || args.len() <= d.params.len())
        });
        if !arity_ok {
            self.diags.push(prpl_diag::expressions::argument_count(
                self.file, line, name,
            ));
        }
        arity_ok
    }

    fn check_call_arguments(
        &mut self,
        decl: &FnDecl,
        params: &[(bool, SoundTy)],
        args: &[(bool, Expr)],
        arg_tys: &[SoundTy],
        line: usize,
        scope: EvalScope<'_>,
    ) -> BTreeMap<String, SoundTy> {
        let mut subst = BTreeMap::new();
        let rest = decl.params.last().is_some_and(|p| p.is_rest);
        let bindings = params.iter().enumerate().chain(
            params
                .iter()
                .enumerate()
                .next_back()
                .filter(|_| rest)
                .into_iter()
                .cycle(),
        );
        for ((i, (is_mut, param)), (arg_ty, (spread, arg_expr))) in
            bindings.zip(arg_tys.iter().zip(args))
        {
            let param_decl = &decl.params[i];
            let exp_ty = match param {
                SoundTy::List(element) if param_decl.is_rest && !spread => element.as_ref(),
                _ => param,
            };
            if *is_mut
                && let Expr::Ident { name: aname, .. } = arg_expr
                && let Some(outer) = scope.cap_outer
                && outer.contains(aname)
            {
                self.diags.push(prpl_diag::expressions::mutable_capture(
                    self.file, line, aname,
                ));
            }
            unify_generic(exp_ty, arg_ty, &mut subst);
            let resolved_exp = substitute_sound_ty(exp_ty, &subst);
            if !*is_mut
                && super::stmt::computed_integer(
                    arg_expr,
                    arg_ty,
                    &resolved_exp,
                    prpl_syntax::ast::AssignOp::Set,
                )
                && prpl_syntax::aliases::parameter_limits(param_decl, |n| {
                    self.declarations.get(n).copied()
                })
                .is_some()
            {
                continue;
            }
            if !is_type_compatible(arg_ty, &resolved_exp, *is_mut) {
                let (code, msg) = classify_type_mismatch(
                    arg_ty,
                    &resolved_exp,
                    &format!("call to '{}'", decl.name),
                );
                self.diags.push(prpl_diag::expressions::argument_type(
                    self.file,
                    line,
                    msg,
                    &describe_sound_ty(&resolved_exp),
                    &describe_sound_ty(arg_ty),
                    code,
                ));
            }
        }
        subst
    }

    fn instantiate_generic_fn_body(
        &mut self,
        decl: &FnDecl,
        params: &[(bool, SoundTy)],
        ret: &SoundTy,
        subst: &BTreeMap<String, SoundTy>,
        allow_any: bool,
    ) {
        if decl.tparams.is_empty() || subst.is_empty() || self.active_instantiations.len() >= 16 {
            return;
        }
        if subst
            .iter()
            .all(|(k, v)| matches!(v, SoundTy::Generic(g) if g == k))
        {
            return;
        }
        let key = format!("{}::{subst:?}", decl.name);
        if !self.active_instantiations.insert(key.clone()) {
            return;
        }
        let mut inst_env = LocalBindings::default();
        for (p, (_, pty)) in decl.params.iter().zip(params.iter()) {
            if let Pattern::Ident(pname) = &p.pat {
                inst_env.insert(pname.clone(), substitute_sound_ty(pty, subst));
            }
        }
        let prev_ret = self.enter_function_result(decl, substitute_sound_ty(ret, subst));
        self.check_block(&decl.body, &mut inst_env, EvalScope::new(allow_any));
        self.current_ret = prev_ret;
        self.active_instantiations.remove(&key);
    }

    fn validate_mem_limit_budget(&mut self, expr: &Expr, line: usize) {
        match expr {
            Expr::Int { value, .. } if *value <= 0 => self
                .diags
                .push(prpl_diag::budget::nonpositive_budget(self.file, line)),
            Expr::Int { unit: Some(u), .. }
                if prpl_stdlib::parse_mem_unit_multiplier(u).is_none() =>
            {
                self.diags
                    .push(prpl_diag::budget::unknown_byte_unit(self.file, line, u));
            }
            Expr::Float { value, .. } if *value <= 0.0 => self
                .diags
                .push(prpl_diag::budget::nonpositive_budget(self.file, line)),
            Expr::Float { unit, .. }
                if unit
                    .as_deref()
                    .is_none_or(|u| prpl_stdlib::parse_mem_unit_multiplier(u).is_none()) =>
            {
                self.diags
                    .push(prpl_diag::budget::missing_byte_unit(self.file, line));
            }
            Expr::Unary {
                op: UnaryOp::Neg, ..
            } => self
                .diags
                .push(prpl_diag::budget::negative_budget(self.file, line)),
            Expr::Str { parts, .. } => {
                if let [StrPart::Literal(raw)] = parts.as_slice()
                    && prpl_stdlib::parse_mem_size_str(raw).is_none()
                {
                    self.diags
                        .push(prpl_diag::budget::invalid_size(self.file, line, raw));
                }
            }
            Expr::Bool { .. } | Expr::Null { .. } | Expr::List { .. } | Expr::Record { .. } => {
                self.diags
                    .push(prpl_diag::budget::invalid_budget_type(self.file, line));
            }
            _ => {}
        }
    }
}

fn select_overload_index(sigs: &[SoundFnSig], arg_tys: &[SoundTy]) -> usize {
    if sigs.len() <= 1 {
        return 0;
    }
    sigs.iter()
        .position(|(params, _)| {
            let mut s = BTreeMap::new();
            params
                .iter()
                .zip(arg_tys.iter())
                .all(|((is_mut, exp), arg)| {
                    unify_generic(exp, arg, &mut s);
                    let res = substitute_sound_ty(exp, &s);
                    is_type_compatible(arg, &res, *is_mut)
                })
        })
        .unwrap_or(0)
}

fn popped_type(queue: Option<&SoundTy>) -> SoundTy {
    match queue {
        Some(SoundTy::MutContainer(kind, elem)) if kind == "Ring" => {
            SoundTy::Optional(elem.clone())
        }
        _ => SoundTy::Unknown,
    }
}

fn valid_route_literals(args: &[(bool, Expr)]) -> bool {
    let [(_, Expr::List { items, .. })] = args else {
        return false;
    };
    let rules = items
        .iter()
        .map(|item| {
            let (false, Expr::Str { parts, .. }) = item else {
                return None;
            };
            let [StrPart::Literal(rule)] = parts.as_slice() else {
                return None;
            };
            Some(rule.as_str())
        })
        .collect::<Option<Vec<_>>>();
    rules
        .and_then(prpl_stdlib::router::Router::compile)
        .is_some()
}
