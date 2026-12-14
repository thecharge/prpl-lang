use super::types::{
    classify_type_mismatch, describe_sound_ty, is_type_compatible, std_module_has_member,
    substitute_sound_ty, unify_generic,
};
use super::{EvalScope, SoundFnSig, SoundTy, SoundnessCtx};
use crate::units::ArrayShape;
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Expr, FnDecl, Pattern, StrPart, UnaryOp};
use std::collections::BTreeMap;

impl SoundnessCtx<'_> {
    pub(super) fn infer_call(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
        env: &BTreeMap<String, SoundTy>,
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
        if !self.fn_sigs.contains_key(name)
            && let Some(ty) = self.infer_builtin_call(name, &arg_tys, line, scope.allow_any)
        {
            return ty;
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
            self.diags.push(Diagnostic::error(
                "E002",
                self.file,
                line,
                format!("{mod_name}.{field} is not defined"),
                format!("The standard module std/{mod_name} has no export named {field}."),
                format!("Check the exported names of std/{mod_name}."),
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
                    self.diags.push(Diagnostic::error(
                        "E005",
                        self.file,
                        line,
                        format!("wrong payload type for {mod_name}.{field}"),
                        "Enum variant payload arguments must match the declared types.",
                        "Pass a value of the declared payload type.",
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
            ("board", "put") => {
                if let (Some(SoundTy::MutContainer(k, elem)), Some(val_ty)) =
                    (arg_tys.first(), arg_tys.get(2))
                    && k == "Board"
                    && !is_type_compatible(val_ty, elem, false)
                {
                    self.diags.push(Diagnostic::error(
                        "E005",
                        self.file,
                        line,
                        "board.put value does not match Board element type",
                        "A Board<T> only accepts values of type T.",
                        "Store a value matching the Board element type.",
                    ));
                }
                SoundTy::Void
            }
            ("queue", "pop") => {
                if let Some(SoundTy::MutContainer(k, elem)) = arg_tys.first()
                    && k == "Ring"
                {
                    return SoundTy::Optional(elem.clone());
                }
                SoundTy::Unknown
            }
            ("http", "serve_fixed") if self.used_std.contains(mod_name) => {
                let signature = [SoundTy::Int(None, None), SoundTy::Text, SoundTy::Text];
                if arg_tys.len() != signature.len()
                    || !arg_tys
                        .iter()
                        .zip(&signature)
                        .all(|(a, e)| is_type_compatible(a, e, false))
                {
                    self.diags.push(Diagnostic::error(
                        "E005",
                        self.file,
                        line,
                        "invalid http.serve_fixed arguments",
                        "The port must be an integer. The path and body must be text.",
                        "Pass (port, path, body).",
                    ));
                }
                SoundTy::Result(Box::new(SoundTy::Int(None, None)), "HttpError".to_owned())
            }
            ("http", "get" | "post" | "put" | "delete" | "request") => {
                SoundTy::Result(Box::new(SoundTy::Unknown), "HttpError".to_owned())
            }
            ("db", "query" | "query_with") => SoundTy::Result(
                Box::new(SoundTy::List(Box::new(SoundTy::Unknown))),
                "DbError".to_owned(),
            ),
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

    fn infer_data_codec(&mut self, field: &str, arg_tys: &[SoundTy], line: usize) -> SoundTy {
        let input_ok = field == "format"
            || matches!(
                arg_tys.first(),
                Some(SoundTy::Text | SoundTy::Data | SoundTy::Unknown)
            );
        if !input_ok || !matches!(arg_tys, [_, SoundTy::Text | SoundTy::Unknown]) {
            self.diags.push(Diagnostic::error("E005", self.file, line,
                format!("invalid arguments to data.{field}"),
                "The codec takes a value and a text format name. Parsing requires text or file contents.",
                "Pass the document or value followed by the format name."));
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
        line: usize,
        allow_any: bool,
    ) -> Option<SoundTy> {
        if name == "any" && !allow_any {
            self.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                "any() is only allowed inside test or prove blocks",
                "Production code cannot call any() value generators.",
                "Move any() into a test or prove block.",
            ));
            return Some(SoundTy::Unknown);
        }
        match name {
            "read" => Some(SoundTy::Data),
            "read_lines" | "read_chunks" => Some(SoundTy::List(Box::new(SoundTy::Text))),
            "now_ms" | "now_ns" => Some(SoundTy::Int(None, None)),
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
            self.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                "matmul inner array dimensions do not match",
                "Matrix multiplication requires (M, K) x (K, N).",
                "Transpose or reshape one of the matrices so inner dimensions match.",
            ));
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
        let subst = self.check_call_arguments(name, params, args, arg_tys, line, scope);
        self.instantiate_generic_fn_body(decl, params, ret, &subst, scope.allow_any);
        substitute_sound_ty(ret, &subst)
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
            self.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                format!("wrong number of arguments in call to '{name}'"),
                "The call passes a different number of arguments than declared.",
                "Pass the declared number of arguments.",
            ));
        }
        arity_ok
    }

    fn check_call_arguments(
        &mut self,
        name: &str,
        params: &[(bool, SoundTy)],
        args: &[(bool, Expr)],
        arg_tys: &[SoundTy],
        line: usize,
        scope: EvalScope<'_>,
    ) -> BTreeMap<String, SoundTy> {
        let mut subst = BTreeMap::new();
        for ((is_mut, exp_ty), (arg_ty, (_, arg_expr))) in
            params.iter().zip(arg_tys.iter().zip(args))
        {
            if *is_mut
                && let Expr::Ident { name: aname, .. } = arg_expr
                && let Some(outer) = scope.cap_outer
                && outer.contains(aname)
            {
                self.diags.push(Diagnostic::error(
                    "E004",
                    self.file,
                    line,
                    format!("`cap` loop cannot pass outer '{aname}' as `mut`"),
                    "Concurrent `cap` iterations cannot pass outside bindings as `mut`.",
                    "Copy the value or collect results with `yield`.",
                ));
            }
            unify_generic(exp_ty, arg_ty, &mut subst);
            let resolved_exp = substitute_sound_ty(exp_ty, &subst);
            let rest_compat = matches!(
                &resolved_exp,
                SoundTy::List(inner) if is_type_compatible(arg_ty, inner, false)
            );
            if !is_type_compatible(arg_ty, &resolved_exp, *is_mut) && !rest_compat {
                let (code, msg) =
                    classify_type_mismatch(arg_ty, &resolved_exp, &format!("call to '{name}'"));
                self.diags.push(Diagnostic::error(
                    code,
                    self.file,
                    line,
                    msg,
                    format!(
                        "Expected `{}`, got `{}` (check `Data` boundary or `mut` invariance).",
                        describe_sound_ty(&resolved_exp),
                        describe_sound_ty(arg_ty)
                    ),
                    "Pass a value matching the parameter type.",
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
        let mut inst_env = BTreeMap::new();
        for (p, (_, pty)) in decl.params.iter().zip(params.iter()) {
            if let Pattern::Ident(pname) = &p.pat {
                inst_env.insert(pname.clone(), substitute_sound_ty(pty, subst));
            }
        }
        let prev_ret = self.current_ret.replace(substitute_sound_ty(ret, subst));
        self.check_block(&decl.body, &mut inst_env, EvalScope::new(allow_any));
        self.current_ret = prev_ret;
        self.active_instantiations.remove(&key);
    }

    fn emit_mem_budget_err(&mut self, code: &str, line: usize, msg: String, why: &str, fix: &str) {
        self.diags
            .push(Diagnostic::error(code, self.file, line, msg, why, fix));
    }

    fn validate_mem_limit_budget(&mut self, expr: &Expr, line: usize) {
        match expr {
            Expr::Int { value, .. } if *value <= 0 => self.emit_mem_budget_err(
                "E045",
                line,
                "mem.limit budget must be greater than zero".to_owned(),
                "A zero or negative memory budget cannot run any allocation.",
                "Pass a positive unit literal such as 14<MB> or 64<KB>.",
            ),
            Expr::Int { unit: Some(u), .. }
                if prpl_stdlib::parse_mem_unit_multiplier(u).is_none() =>
            {
                self.emit_mem_budget_err(
                    "E012",
                    line,
                    format!("invalid memory unit '<{u}>' in mem.limit"),
                    "mem.limit requires a byte unit (B, KB, MB, GB, TB, KiB, MiB, GiB, TiB).",
                    "Use a byte unit literal such as 14<MB> or 512<KB>.",
                );
            }
            Expr::Float { value, .. } if *value <= 0.0 => self.emit_mem_budget_err(
                "E045",
                line,
                "mem.limit budget must be greater than zero".to_owned(),
                "A zero or negative memory budget cannot run any allocation.",
                "Pass a positive unit literal such as 14<MB> or 64<KB>.",
            ),
            Expr::Float { unit, .. }
                if unit
                    .as_deref()
                    .is_none_or(|u| prpl_stdlib::parse_mem_unit_multiplier(u).is_none()) =>
            {
                self.emit_mem_budget_err(
                    "E012",
                    line,
                    "invalid memory unit in mem.limit".to_owned(),
                    "mem.limit requires an integer or byte unit (B, KB, MB, GB, TB).",
                    "Use a byte unit literal such as 14<MB> or 64<KB>.",
                );
            }
            Expr::Unary {
                op: UnaryOp::Neg, ..
            } => self.emit_mem_budget_err(
                "E045",
                line,
                "mem.limit budget cannot be negative".to_owned(),
                "Memory limits must be positive byte sizes.",
                "Pass a positive unit literal such as 14<MB>.",
            ),
            Expr::Str { parts, .. } => {
                if let [StrPart::Literal(raw)] = parts.as_slice()
                    && prpl_stdlib::parse_mem_size_str(raw).is_none()
                {
                    self.emit_mem_budget_err(
                        "E045",
                        line,
                        format!("invalid mem.limit budget '{raw}'"),
                        "Memory budget strings must be a positive number with B, KB, MB, GB, or TB.",
                        "Use a unit literal like 14<MB> or a valid size like \"64MB\".",
                    );
                }
            }
            Expr::Bool { .. } | Expr::Null { .. } | Expr::List { .. } | Expr::Record { .. } => {
                self.emit_mem_budget_err(
                    "E005",
                    line,
                    "mem.limit budget must be a byte size".to_owned(),
                    "mem.limit expects a byte unit literal (14<MB>), int, or size string.",
                    "Pass a byte budget such as 14<MB>.",
                );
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
