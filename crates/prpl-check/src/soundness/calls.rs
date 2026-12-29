#[cfg(test)]
mod collection_tests;

use super::LocalBindings;
use super::types::{
    classify_type_mismatch, describe_sound_ty, is_type_compatible, std_module_has_member,
    substitute_sound_ty, unify_generic,
};
use super::{EvalScope, SoundFnSig, SoundTy, SoundnessCtx};
use crate::units::ArrayShape;
use prpl_syntax::ast::{Expr, FnDecl, Pattern, StrPart, UnaryOp};
use std::collections::BTreeMap;

fn reduction_type(ty: &SoundTy, mean: bool) -> Option<SoundTy> {
    let (SoundTy::List(elem) | SoundTy::Array(elem, _)) = ty else {
        return None;
    };
    match elem.as_ref() {
        SoundTy::Float(dims) => Some(SoundTy::Float(dims.clone())),
        SoundTy::Int(..) if mean => Some(SoundTy::Float(crate::units::UnitDim::default())),
        SoundTy::Int(..) => Some(SoundTy::Int(None, None)),
        _ => None,
    }
}

impl SoundnessCtx<'_> {
    pub(super) fn infer_call(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let user_call = matches!(callee, Expr::Ident { name, .. }
            if self.fn_sigs.contains_key(name) && !env.contains_key(name));
        if !user_call {
            self.check_indirect_modes(callee, args, env, line);
        }
        if let Some(mapped) = self.mapped_call(callee, args, line, env, scope) {
            return mapped;
        }
        self.check_frame_apply(callee, args, line, env, scope);
        let arg_tys = self.infer_arguments(callee, args, env, scope);
        if arg_tys
            .iter()
            .any(|ty| matches!(ty, SoundTy::Indexed { .. }))
        {
            env.present.clear();
        }
        if let Expr::Field { value, field, .. } = callee {
            if self.is_module_or_enum(value, env) {
                return self.infer_field_call(value, field, args, &arg_tys, line);
            }
            let receiver = self.infer_expr(value, env, scope);
            return self.infer_method(&receiver, field, args, &arg_tys, line);
        }
        let Expr::Ident { name, .. } = callee else {
            let value = self.infer_expr(callee, env, scope);
            return self.invoke_value("expression", &value, args, &arg_tys, line);
        };
        if let Some(output) = self.local_call(name, args, &arg_tys, line, env, scope) {
            return output;
        }
        if let Some(count) = self.external_arities.get(name) {
            self.check_fixed_arity(name, *count, args, line);
            return SoundTy::Unknown;
        }
        if !self.fn_sigs.contains_key(name)
            && let Some(ty) = self.infer_builtin_call(
                name,
                &arg_tys,
                args.get(2).map(|(_, arg)| arg),
                line,
                scope,
            )
        {
            return ty;
        }
        self.infer_user_fn_call(name, args, arg_tys, line, env, scope)
    }

    pub(super) fn infer_list_sum(&mut self, ty: &SoundTy, line: usize) -> SoundTy {
        self.check_builtin_parameters("sum", std::slice::from_ref(ty), line, false);
        reduction_type(ty, false).unwrap_or(SoundTy::Unknown)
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
            if !self.check_fixed_arity(field, payload_tys.len(), args, line) {
                return SoundTy::Unknown;
            }
            for (exp_ty, arg_ty) in payload_tys.iter().zip(arg_tys.iter()) {
                if !is_type_compatible(arg_ty, exp_ty, false) {
                    self.diags.push(prpl_diag::expressions::payload_type(
                        self.file, line, mod_name, field,
                    ));
                }
            }
            return SoundTy::Enum(mod_name.clone());
        }
        if self.enums.contains_key(mod_name) {
            self.diags.push(prpl_diag::soundness::unknown_enum_variant(
                self.file, line, mod_name, field,
            ));
            return SoundTy::Unknown;
        }
        let before = self.diags.len();
        let result = self.infer_module_call(mod_name, field, args, arg_tys, line);
        if before == self.diags.len() && self.used_std.contains(mod_name) {
            self.check_export_arity(mod_name, field, args, line);
        }
        result
    }

    fn infer_module_call(
        &mut self,
        mod_name: &str,
        field: &str,
        args: &[(bool, Expr)],
        arg_tys: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        if self.used_std.contains(mod_name) {
            match mod_name {
                "gpu" if field == "dispatch" => return self.infer_dispatch(args, arg_tys, line),
                "graph" => return self.infer_graph(field, arg_tys, line),
                "optimize" => return self.infer_optimize(field, args, arg_tys, line),
                "sort" => return Self::infer_sort(field, arg_tys),
                "search" => return Self::infer_search(field),
                "integrate" => return self.infer_integrate(field, args, arg_tys, line),
                "iso" => return self.infer_registry(field, arg_tys, line),
                "decimal" => self.check_decimal_operands(field, arg_tys, line),
                "time" => {
                    if let Some(output) = self.infer_temporal(field, arg_tys, line) {
                        return output;
                    }
                }
                _ => {
                    if let Some(output) = self.infer_numeric_module(mod_name, field, arg_tys, line)
                    {
                        return output;
                    }
                }
            }
        }
        self.infer_stdlib_field_call(mod_name, field, args, arg_tys, line)
    }

    fn infer_sort(field: &str, arg_tys: &[SoundTy]) -> SoundTy {
        let first = arg_tys.first().cloned().unwrap_or(SoundTy::Unknown);
        match field {
            "radix" | "radix_parallel" | "unstable" | "stable" | "topk" => first,
            "argsort" => SoundTy::List(Box::new(SoundTy::Int(None, None))),
            "is_sorted" => SoundTy::Bool,
            "nth" => match first {
                SoundTy::List(elem) => *elem,
                _ => SoundTy::Unknown,
            },
            _ => SoundTy::Unknown,
        }
    }

    fn infer_search(field: &str) -> SoundTy {
        match field {
            "eytzinger_build" | "btree_build" => SoundTy::List(Box::new(SoundTy::Int(None, None))),
            "binary" | "lower_bound" | "upper_bound" | "interp" | "eytzinger" | "btree" => {
                SoundTy::Int(None, None)
            }
            _ => SoundTy::Unknown,
        }
    }

    fn infer_numeric_module(
        &mut self,
        module: &str,
        field: &str,
        args: &[SoundTy],
        line: usize,
    ) -> Option<SoundTy> {
        Some(match module {
            "math" => self.infer_math(field, args, line),
            "stats" if prpl_stdlib::inference::arity(field).is_some() => {
                self.infer_statistic(field, args, line)
            }
            "fft" => self.infer_fft(field, args, line),
            "interpolate" => self.infer_interpolate(field, args, line),
            "sparse" => self.infer_sparse(field, args, line),
            "spatial" => self.infer_spatial(field, args, line),
            "ndimage" => self.infer_ndimage(field, args, line),
            "plot" => self.infer_plot(field, args, line),
            "linalg" => self.infer_linalg(field, args, line),
            "signal" => self.infer_signal(field, args, line),
            "frame" => self.infer_frame(field, args, line),
            "array" => self.infer_num(field, args, line),
            _ => return None,
        })
    }

    fn infer_sys_std_call(mod_name: &str, field: &str) -> Option<SoundTy> {
        let int = SoundTy::Int(None, None);
        let io_err = |ok| SoundTy::Result(Box::new(ok), "IoError".to_owned());
        let net_err = |ok| SoundTy::Result(Box::new(ok), "NetError".to_owned());
        match (mod_name, field) {
            ("path", "is_abs") => Some(SoundTy::Bool),
            ("path", "split") | ("fs", "list_names") => {
                Some(SoundTy::List(Box::new(SoundTy::Text)))
            }
            ("path", _) | ("fs", "temp_dir") => Some(SoundTy::Text),
            ("net", "tcp_close" | "udp_close") => Some(SoundTy::Void),
            (
                "net",
                "tcp_listen" | "tcp_accept" | "tcp_connect" | "tcp_write" | "udp_bind"
                | "udp_send_to",
            ) => Some(net_err(int)),
            ("net", "tcp_read" | "local_addr") => Some(net_err(SoundTy::Text)),
            ("net", "dns_lookup") => Some(net_err(SoundTy::List(Box::new(SoundTy::Text)))),
            ("net", "udp_recv_from") => Some(net_err(SoundTy::Unknown)),
            (
                "fs",
                "mkdir" | "mkdir_all" | "remove" | "remove_all" | "rename" | "append"
                | "write_bytes" | "symlink" | "chmod",
            ) => Some(io_err(SoundTy::Void)),
            ("fs", "copy") => Some(io_err(int)),
            ("fs", "read_bytes") => Some(io_err(SoundTy::List(Box::new(int)))),
            ("fs", "readlink" | "canonicalize" | "temp_file") => Some(io_err(SoundTy::Text)),
            _ => None,
        }
    }

    fn infer_os_http_call(mod_name: &str, field: &str) -> Option<SoundTy> {
        let int = SoundTy::Int(None, None);
        match (mod_name, field) {
            (
                "http",
                "get" | "post" | "put" | "patch" | "head" | "options" | "delete" | "request"
                | "serve_tls" | "url_parse" | "url_resolve" | "ws_frame_decode",
            ) => Some(SoundTy::Result(
                Box::new(SoundTy::Unknown),
                "HttpError".to_owned(),
            )),
            ("http", "url_format" | "query_stringify" | "set_cookie" | "ws_accept_key") => {
                Some(SoundTy::Text)
            }
            ("http", "ws_frame_encode") => Some(SoundTy::List(Box::new(int))),
            ("os", "pid" | "ppid" | "uid" | "gid" | "cpu_count") => Some(int),
            ("os", "hostname" | "platform" | "arch" | "stdin_read_all") => Some(SoundTy::Text),
            ("os", "cwd") => Some(SoundTy::Result(
                Box::new(SoundTy::Text),
                "IoError".to_owned(),
            )),
            ("os", "chdir") => Some(SoundTy::Result(
                Box::new(SoundTy::Void),
                "IoError".to_owned(),
            )),
            ("os", "set_env" | "unset_env" | "exit" | "stdout_write" | "stderr_write") => {
                Some(SoundTy::Void)
            }
            _ => None,
        }
    }

    fn infer_stdlib_field_call(
        &mut self,
        mod_name: &str,
        field: &str,
        args: &[(bool, Expr)],
        arg_tys: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        if let Some(ty) = self
            .used_std
            .contains(mod_name)
            .then(|| Self::infer_sys_std_call(mod_name, field))
            .flatten()
            .or_else(|| Self::infer_os_http_call(mod_name, field))
        {
            return ty;
        }
        self.infer_stdlib_remaining(mod_name, field, args, arg_tys, line)
    }

    fn infer_stdlib_remaining(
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
            ("board" | "map" | "queue", _) if self.used_std.contains(mod_name) => {
                self.infer_collection_call(mod_name, field, arg_tys, line)
            }
            ("http", "Router" | "route") if self.used_std.contains(mod_name) => {
                self.infer_router(field, args, arg_tys, line)
            }
            ("http", "serve_fixed") if self.used_std.contains(mod_name) => {
                self.infer_fixed_http(arg_tys, line)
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

    fn infer_collection_call(
        &mut self,
        module: &str,
        field: &str,
        args: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        match (module, field) {
            ("board", "put") => self.infer_board_put(args, line),
            ("board" | "map", "get") => {
                let item = match args.first() {
                    Some(SoundTy::MutContainer(_, inner)) => inner.clone(),
                    _ => Box::new(SoundTy::Unknown),
                };
                SoundTy::Optional(item)
            }
            ("queue", "pop") => popped_type(args.first()),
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
        self.builtin_result(name, arg_tys, line)
    }

    fn builtin_result(&mut self, name: &str, arg_tys: &[SoundTy], line: usize) -> Option<SoundTy> {
        match name {
            "read" => Some(SoundTy::Data),
            "write" | "write_csv" | "write_json" => Some(SoundTy::Result(
                Box::new(SoundTy::Bool),
                "IoError".to_owned(),
            )),
            "print" | "eprint" | "assert" | "sleep" => Some(SoundTy::Void),
            "decimal" => Some(SoundTy::Decimal),
            "read_lines" | "read_chunks" => Some(SoundTy::List(Box::new(SoundTy::Text))),
            "now_ms" | "now_ns" | "dot_i8" | "norm2_i8" | "int" | "len" | "byte_len" | "div" => {
                Some(SoundTy::Int(None, None))
            }
            "text" => Some(SoundTy::Text),
            "float" => Some(SoundTy::Float(crate::units::UnitDim::default())),
            "range" => Some(SoundTy::List(Box::new(SoundTy::Int(None, None)))),
            "fill" => Some(SoundTy::List(Box::new(
                arg_tys.get(1).cloned().unwrap_or(SoundTy::Int(None, None)),
            ))),
            "matmul" => self.infer_matmul_call(arg_tys, line),
            "sum" | "mean" => arg_tys
                .first()
                .and_then(|ty| reduction_type(ty, name == "mean")),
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
        mut arg_tys: Vec<SoundTy>,
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let (Some(sigs), Some(decls)) = (
            self.fn_sigs.get(name).cloned(),
            self.fn_decls.get(name).cloned(),
        ) else {
            return SoundTy::Unknown;
        };
        let count = super::methods::fixed_count(args);
        let Some(chosen_idx) = select_overload_index(&decls, &sigs, &arg_tys, count) else {
            self.diags.push(prpl_diag::expressions::argument_count(
                self.file, line, name,
            ));
            return SoundTy::Unknown;
        };
        // Arity is known in the generic body, but dispatch on a bare type
        // variable is not. Revisit this call for each concrete substitution
        // before using an overload's result, including any error alternative.
        if sigs.len() > 1 && matches!(arg_tys.first(), Some(SoundTy::Generic(_))) {
            return SoundTy::Unknown;
        }
        let Some(((params, ret), decl)) = sigs.get(chosen_idx).zip(decls.get(chosen_idx)) else {
            return SoundTy::Unknown;
        };
        let fixed = decl.params.iter().take_while(|p| !p.is_rest).count();
        if args.iter().take(fixed).any(|(spread, _)| *spread) {
            self.diags
                .push(prpl_diag::soundness::fixed_spread(self.file, line));
        }
        // A writable slot retains its declared type even when a guard refined the current value.
        for (((writable, _), (_, arg)), actual) in params.iter().zip(args).zip(&mut arg_tys) {
            if *writable
                && let Expr::Ident { name, .. } = arg
                && let Some(declared) = env.get(name)
            {
                actual.clone_from(declared);
            }
        }
        let (subst, dims) = self.check_call_arguments(decl, params, args, &arg_tys, line, scope);
        self.check_argument_modes(&decl.params, args, env, line);
        let caller = self.file;
        if let Some(path) = self
            .fn_sources
            .get(name)
            .and_then(|paths| paths.get(chosen_idx))
        {
            self.file = path;
        }
        self.instantiate_generic_fn_body(decl, params, ret, &subst, scope.allow_any);
        self.file = caller;
        let mut result = substitute_sound_ty(ret, &subst);
        dims.resolve(&mut result);
        if decl.ret.as_ref().is_some_and(|ret| ret.is_yield) {
            SoundTy::List(Box::new(result))
        } else {
            result
        }
    }

    fn check_call_arguments(
        &mut self,
        decl: &FnDecl,
        params: &[(bool, SoundTy)],
        args: &[(bool, Expr)],
        arg_tys: &[SoundTy],
        line: usize,
        scope: EvalScope<'_>,
    ) -> (BTreeMap<String, SoundTy>, super::arrays::Dimensions) {
        let mut dims = super::arrays::Dimensions::default();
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
            if *arg_ty == SoundTy::Void {
                self.diags
                    .push(prpl_diag::soundness::void_value(self.file, line));
                continue;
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
            let actual = super::indexed::contextual(arg_expr, arg_ty, &resolved_exp);
            if dims.check(
                arg_expr,
                &actual,
                (*is_mut, &resolved_exp),
                self.file,
                line,
                &mut self.diags,
            ) {
                continue;
            }
            self.check_argument_type(&decl.name, line, &actual, &resolved_exp, *is_mut);
        }
        (subst, dims)
    }

    pub(super) fn check_argument_type(
        &mut self,
        name: &str,
        line: usize,
        actual: &SoundTy,
        expected: &SoundTy,
        is_mut: bool,
    ) {
        if !is_type_compatible(actual, expected, is_mut) {
            let (code, msg) =
                classify_type_mismatch(actual, expected, &format!("call to '{name}'"));
            self.diags.push(prpl_diag::expressions::argument_type(
                self.file,
                line,
                msg,
                &describe_sound_ty(expected),
                &describe_sound_ty(actual),
                code,
            ));
        }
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
                if p.is_mut {
                    inst_env.make_writable(&p.pat);
                }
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

fn select_overload_index(
    decls: &[FnDecl],
    sigs: &[SoundFnSig],
    arg_tys: &[SoundTy],
    count: Option<usize>,
) -> Option<usize> {
    let mut viable = decls
        .iter()
        .enumerate()
        .filter(|(_, decl)| count.is_none_or(|n| decl.accepts_count(n)));
    let first = viable.clone().next()?.0;
    if sigs.len() <= 1 {
        return Some(first);
    }
    let matched = viable.find(|(index, _)| {
        let (params, _) = &sigs[*index];
        let mut s = BTreeMap::new();
        params
            .iter()
            .zip(arg_tys.iter())
            .all(|((is_mut, exp), arg)| {
                unify_generic(exp, arg, &mut s);
                let res = substitute_sound_ty(exp, &s);
                is_type_compatible(arg, &res, *is_mut)
            })
    });
    Some(matched.map_or(first, |(idx, _)| idx))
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
