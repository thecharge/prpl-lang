use super::types::{
    check_record_literal_compat, classify_type_mismatch, describe_sound_ty,
    infer_list_literal_shape, is_type_compatible, lower_sound_ty_ctx, shape_matches_dims,
    type_expr_short_name,
};
use super::{EvalScope, SoundFnSig, SoundRecordDef, SoundTy, SoundnessCtx};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{
    AssignOp, Block, ElseBranch, Expr, FnDecl, IsTarget, Item, Pattern, Program, Stmt, TypeDecl,
    TypeExpr,
};
use std::collections::{BTreeMap, BTreeSet};

impl<'a> SoundnessCtx<'a> {
    pub(super) fn new(program: &Program, file: &'a str) -> Self {
        let mut ctx = Self {
            file,
            field_query: None,
            enums: BTreeMap::new(),
            enum_payloads: BTreeMap::new(),
            records: BTreeMap::new(),
            fn_sigs: BTreeMap::new(),
            fn_decls: BTreeMap::new(),
            used_std: BTreeSet::new(),
            current_ret: None,
            handled_err_variants: BTreeMap::new(),
            active_instantiations: BTreeSet::new(),
            diags: Vec::new(),
        };
        ctx.collect_imports_and_enums(program);
        ctx.collect_payloads_and_records(program);
        ctx.check_record_annotations(program);
        ctx.collect_fn_signatures(program);
        ctx
    }

    fn collect_imports_and_enums(&mut self, program: &Program) {
        for item in &program.items {
            if let Item::Use { path, .. } = item
                && let Some(mod_name) = path.strip_prefix("std/")
            {
                self.used_std.insert(mod_name.to_owned());
            }
            if let Item::EnumDecl(ed) = unwrap_export(item) {
                self.enums.insert(
                    ed.name.clone(),
                    ed.variants.iter().map(|v| v.name.clone()).collect(),
                );
            }
        }
    }

    fn collect_payloads_and_records(&mut self, program: &Program) {
        let empty_tp = BTreeSet::new();
        for item in &program.items {
            match unwrap_export(item) {
                Item::EnumDecl(ed) => {
                    for v in &ed.variants {
                        let ptys = v
                            .fields
                            .iter()
                            .map(|t| lower_sound_ty_ctx(t, &self.enums, &self.records, &empty_tp))
                            .collect();
                        self.enum_payloads
                            .insert((ed.name.clone(), v.name.clone()), ptys);
                    }
                }
                Item::TypeDecl(td) => self.register_record_decl(td),
                _ => {}
            }
        }
    }

    fn register_union(&mut self, td: &TypeDecl, parts: &[TypeExpr]) {
        let union = lower_sound_ty_ctx(&td.ty, &self.enums, &self.records, &BTreeSet::new());
        if let SoundTy::Union(members) = &union {
            for (member, ty) in parts.iter().zip(members) {
                if *ty == SoundTy::Unknown
                    && let TypeExpr::Named { path, .. } = member
                {
                    self.diags.push(Diagnostic::error(
                        "E005",
                        self.file,
                        td.line,
                        format!("unresolved union member {}", path.join(".")),
                        "Union aliases require known member types.",
                        "Declare the member before the union alias.",
                    ));
                }
            }
        }
        self.register_alias(td, union);
    }

    fn register_alias(&mut self, td: &TypeDecl, ty: SoundTy) {
        self.records.insert(
            td.name.clone(),
            SoundRecordDef {
                supports_type_test: false,
                alias: Some(ty),
                fields: BTreeMap::new(),
                defaults: BTreeSet::new(),
                type_params: Some(Vec::new()),
                nominal: false,
            },
        );
    }

    fn register_record_decl(&mut self, td: &TypeDecl) {
        if let TypeExpr::Union(parts) = &td.ty {
            self.register_union(td, parts);
            return;
        }
        let mut base = &td.ty;
        while let TypeExpr::Check { base: inner, .. } = base {
            base = inner;
        }
        let TypeExpr::Record(fields) = base else {
            if td.tparams.is_empty() {
                let ty = lower_sound_ty_ctx(base, &self.enums, &self.records, &BTreeSet::new());
                if matches!(
                    ty,
                    SoundTy::Text | SoundTy::Bool | SoundTy::Int(..) | SoundTy::Float(_)
                ) {
                    self.register_alias(td, ty);
                }
            }
            return;
        };
        let type_params: Option<Vec<_>> = td
            .tparams
            .iter()
            .map(|param| param.value_ty.is_none().then(|| param.name.clone()))
            .collect();
        let names: BTreeSet<_> = type_params.iter().flatten().cloned().collect();
        if type_params
            .as_ref()
            .is_some_and(|params| params.len() != names.len())
        {
            self.diags.push(Diagnostic::error(
                "E005",
                self.file,
                td.line,
                format!("duplicate type parameter on {}", td.name),
                "Each record parameter needs a unique name.",
                "Rename the repeated parameter.",
            ));
        }
        let mut f_map = BTreeMap::new();
        let mut defaults = BTreeSet::new();
        let nominal = td
            .decorators
            .iter()
            .any(|d| matches!(d.name.as_str(), "pack" | "align"));
        for f in fields {
            let mut fty = lower_sound_ty_ctx(&f.ty, &self.enums, &self.records, &names);
            if f.optional && !matches!(fty, SoundTy::Optional(_)) {
                fty = SoundTy::Optional(Box::new(fty));
            }
            if f.optional || f.default.is_some() || matches!(fty, SoundTy::Optional(_)) {
                defaults.insert(f.name.clone());
            }
            f_map.insert(f.name.clone(), fty);
        }
        self.records.insert(
            td.name.clone(),
            SoundRecordDef {
                supports_type_test: td.tparams.is_empty()
                    && fields.iter().all(|field| field.guard_scalar().is_some()),
                alias: None,
                fields: f_map,
                defaults,
                type_params,
                nominal,
            },
        );
    }

    fn collect_fn_signatures(&mut self, program: &Program) {
        for item in &program.items {
            if let Item::FnDecl(fd) = unwrap_export(item) {
                let sig = self.lower_fn_sig(fd);
                self.fn_sigs.entry(fd.name.clone()).or_default().push(sig);
                self.fn_decls
                    .entry(fd.name.clone())
                    .or_default()
                    .push(fd.clone());
            }
        }
    }

    fn lower_fn_sig(&self, fd: &FnDecl) -> SoundFnSig {
        let tp_set: BTreeSet<String> = fd.tparams.iter().map(|t| t.name.clone()).collect();
        let params = fd
            .params
            .iter()
            .map(|p| {
                (
                    p.is_mut,
                    lower_sound_ty_ctx(&p.ty, &self.enums, &self.records, &tp_set),
                )
            })
            .collect();
        let ret = fd.ret.as_ref().map_or(SoundTy::Void, |r| {
            let ok = lower_sound_ty_ctx(&r.ok_ty, &self.enums, &self.records, &tp_set);
            if let Some(err) = &r.err_ty {
                SoundTy::Result(Box::new(ok), type_expr_short_name(err))
            } else {
                ok
            }
        });
        (params, ret)
    }

    pub(super) fn run(&mut self, program: &Program) {
        let mut top_env: BTreeMap<String, SoundTy> = BTreeMap::new();
        let top_scope = EvalScope::new(false);
        let test_scope = EvalScope::new(true);
        for item in &program.items {
            match item {
                Item::FnDecl(fd) => self.check_fn(fd),
                Item::Export { item: inner, .. } => {
                    if let Item::FnDecl(fd) = inner.as_ref() {
                        self.check_fn(fd);
                    } else if let Item::Stmt(s) = inner.as_ref() {
                        self.check_stmt(s, &mut top_env, top_scope);
                    }
                }
                Item::TestDecl(td) => {
                    let mut env = BTreeMap::new();
                    self.check_block(&td.body, &mut env, test_scope);
                }
                Item::ProveDecl(pd) => {
                    let mut env = BTreeMap::new();
                    self.check_block(&pd.body, &mut env, test_scope);
                }
                Item::Stmt(s) => self.check_stmt(s, &mut top_env, top_scope),
                _ => {}
            }
        }
    }

    fn check_fn(&mut self, fd: &FnDecl) {
        let tp_set: BTreeSet<String> = fd.tparams.iter().map(|t| t.name.clone()).collect();
        let mut env = BTreeMap::new();
        for p in &fd.params {
            if let Pattern::Ident(name) = &p.pat {
                env.insert(
                    name.clone(),
                    lower_sound_ty_ctx(&p.ty, &self.enums, &self.records, &tp_set),
                );
            }
        }
        let ret_ty = fd.ret.as_ref().map_or(SoundTy::Void, |r| {
            let ok = lower_sound_ty_ctx(&r.ok_ty, &self.enums, &self.records, &tp_set);
            if let Some(err) = &r.err_ty {
                SoundTy::Result(Box::new(ok), type_expr_short_name(err))
            } else {
                ok
            }
        });
        let prev_ret = self.current_ret.replace(ret_ty);
        let prev_handled = std::mem::take(&mut self.handled_err_variants);
        self.check_block(&fd.body, &mut env, EvalScope::new(false));
        self.check_enum_exhaustiveness(&fd.body, &env);
        self.handled_err_variants = prev_handled;
        self.current_ret = prev_ret;
    }

    pub(super) fn check_block(
        &mut self,
        block: &Block,
        env: &mut BTreeMap<String, SoundTy>,
        scope: EvalScope<'_>,
    ) {
        for stmt in &block.stmts {
            self.check_stmt(stmt, env, scope);
        }
    }

    fn check_stmt(
        &mut self,
        stmt: &Stmt,
        env: &mut BTreeMap<String, SoundTy>,
        scope: EvalScope<'_>,
    ) {
        match stmt {
            Stmt::Let {
                is_mut,
                pat,
                ty,
                value,
                line,
                ..
            } => self.check_let_stmt(
                LetBinding {
                    is_mut: *is_mut,
                    pat,
                    ty: ty.as_ref(),
                    value,
                    line: *line,
                },
                env,
                scope,
            ),
            Stmt::Assign {
                target,
                op,
                value,
                line,
            } => self.check_assign_stmt(target, *op, value, *line, env, scope),
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => self.check_if_stmt(cond, then_block, else_branch.as_ref(), env, scope),
            Stmt::Expr { expr, .. }
            | Stmt::Yield { value: expr, .. }
            | Stmt::Defer { expr, .. } => {
                let _ = self.infer_expr(expr, env, scope);
            }
            Stmt::Return {
                value: Some(v),
                line,
            } => self.check_return_stmt(v, *line, env, scope),
            Stmt::Exit {
                message: Some(v), ..
            } => {
                let _ = self.infer_expr(v, env, scope);
            }
            _ => {}
        }
    }

    fn check_assign_stmt(
        &mut self,
        target: &Expr,
        op: AssignOp,
        value: &Expr,
        line: usize,
        env: &BTreeMap<String, SoundTy>,
        scope: EvalScope<'_>,
    ) {
        if let Expr::Ident { name, .. } = target
            && let Some(outer) = scope.cap_outer
            && outer.contains(name)
        {
            self.diags.push(Diagnostic::error(
                "E004",
                self.file,
                line,
                format!("cap loop cannot write outer value '{name}'"),
                "Concurrent cap iterations cannot mutate outside bindings.",
                "Yield values from the cap loop or use a Board<T>.",
            ));
        }
        // `x op= v` has the same type and unit rules as `x = x op v` (Gap 23).
        let actual = match crate::checker::assign_op_to_binop(op) {
            Some(bin) => {
                let combined = Expr::Binary {
                    op: bin,
                    left: Box::new(target.clone()),
                    right: Box::new(value.clone()),
                    line,
                };
                self.infer_expr(&combined, env, scope)
            }
            None => self.infer_expr(value, env, scope),
        };
        if let Expr::Ident { name, .. } = target
            && let Some(declared) = env.get(name).cloned()
        {
            self.check_declared_type(false, value, &actual, &declared, line, "assignment");
        }
    }

    fn check_return_stmt(
        &mut self,
        value: &Expr,
        line: usize,
        env: &BTreeMap<String, SoundTy>,
        scope: EvalScope<'_>,
    ) {
        let got = self.infer_expr(value, env, scope);
        if let Some(expected) = &self.current_ret {
            let exp_ok = if let SoundTy::Result(ok, err) = expected {
                match &got {
                    SoundTy::Enum(name) if name == err => return,
                    SoundTy::Result(value, name) => {
                        if name != err || !is_type_compatible(value, ok, false) {
                            self.diags.push(Diagnostic::error(
                                "E005",
                                self.file,
                                line,
                                format!("return does not match {}", describe_sound_ty(expected)),
                                "Both parts of a forwarded result must match the declared return type.",
                                "Handle the error or return a compatible result.",
                            ));
                        }
                        return;
                    }
                    _ => ok.as_ref(),
                }
            } else {
                expected
            };
            // T is fixed by the caller. A concrete value cannot satisfy every T.
            if matches!(exp_ok, SoundTy::Generic(_))
                && !matches!(got, SoundTy::Unknown)
                && &got != exp_ok
            {
                self.diags.push(Diagnostic::error(
                    "E005",
                    self.file,
                    line,
                    format!(
                        "expected generic return {}, got {}",
                        describe_sound_ty(exp_ok),
                        describe_sound_ty(&got)
                    ),
                    "The caller selects the return type argument.",
                    "Return a value of that same type parameter.",
                ));
            }
            if matches!(
                exp_ok,
                SoundTy::Int(Some(_), _)
                    | SoundTy::Int(_, Some(_))
                    | SoundTy::Text
                    | SoundTy::Bool
                    | SoundTy::Null
                    | SoundTy::Record { .. }
                    | SoundTy::Union(_)
                    | SoundTy::AppliedRecord(..)
            ) && !matches!(&got, SoundTy::Generic(_))
                && !is_type_compatible(&got, exp_ok, false)
                && !check_record_literal_compat(&got, exp_ok, &self.records)
            {
                self.diags.push(Diagnostic::error(
                    "E005",
                    self.file,
                    line,
                    format!("return does not match {}", describe_sound_ty(exp_ok)),
                    "The returned value must match the declared result type.",
                    "Return a value of the declared type.",
                ));
            }
            if let (SoundTy::Float(u1), SoundTy::Float(u2)) = (&got, exp_ok)
                && u1 != u2
            {
                self.diags.push(Diagnostic::error(
                    "E012",
                    self.file,
                    line,
                    format!(
                        "return unit '{}' does not match declared '{}'",
                        u1.format_canonical(),
                        u2.format_canonical()
                    ),
                    "Both sides must have the same unit.",
                    "Convert the value to the declared unit before returning.",
                ));
            }
        }
    }

    fn check_if_stmt(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&ElseBranch>,
        env: &mut BTreeMap<String, SoundTy>,
        scope: EvalScope<'_>,
    ) {
        let _ = self.infer_expr(cond, env, scope);
        let mut then_env = env.clone();
        if let Expr::Is {
            expr,
            target: IsTarget::Named { path, .. },
            ..
        } = cond
            && let Expr::Ident { name, .. } = expr.as_ref()
            && path.len() == 1
        {
            let ty = lower_sound_ty_ctx(
                &TypeExpr::Named {
                    path: path.clone(),
                    args: vec![],
                },
                &self.enums,
                &self.records,
                &BTreeSet::new(),
            );
            then_env.insert(name.clone(), ty);
        }
        self.check_block(then_block, &mut then_env, scope);
        self.apply_early_exit_narrowing(cond, then_block, env);
        if let Some(eb) = else_branch {
            let mut else_env = env.clone();
            match eb {
                ElseBranch::Block(b) => self.check_block(b, &mut else_env, scope),
                ElseBranch::ElseIf(inner) => self.check_stmt(inner, &mut else_env, scope),
            }
        }
    }

    fn apply_early_exit_narrowing(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        env: &mut BTreeMap<String, SoundTy>,
    ) {
        let then_exits = then_block
            .stmts
            .iter()
            .any(|s| matches!(s, Stmt::Return { .. } | Stmt::Exit { .. }));
        if !then_exits {
            return;
        }
        let Expr::Is { expr, target, .. } = cond else {
            return;
        };
        let Expr::Ident { name, .. } = expr.as_ref() else {
            return;
        };
        let Some(cur_ty) = env.get(name).cloned() else {
            return;
        };
        match (target, cur_ty) {
            (IsTarget::Named { path, .. }, SoundTy::Union(members)) => {
                if let [tested] = path.as_slice() {
                    let mut remaining = members;
                    remaining.retain(
                        |ty| !matches!(ty, SoundTy::Record { name: Some(n), .. } if n == tested),
                    );
                    if let [last] = remaining.as_slice() {
                        env.insert(name.clone(), last.clone());
                    }
                }
            }
            (IsTarget::Null, SoundTy::Optional(inner)) => {
                env.insert(name.clone(), *inner);
            }
            (IsTarget::Named { path, .. }, SoundTy::Result(inner, err_name)) => {
                if path.len() == 1 {
                    env.insert(name.clone(), *inner);
                } else if path.len() == 2 && path[0] == err_name {
                    let handled = self.handled_err_variants.entry(name.clone()).or_default();
                    handled.insert(path[1].clone());
                    if let Some(all_variants) = self.enums.get(&err_name)
                        && all_variants.is_subset(handled)
                    {
                        env.insert(name.clone(), *inner);
                    }
                }
            }
            _ => {}
        }
    }

    fn check_let_stmt(
        &mut self,
        binding: LetBinding<'_>,
        env: &mut BTreeMap<String, SoundTy>,
        scope: EvalScope<'_>,
    ) {
        if let Some(ty) = binding.ty {
            self.check_record_args(ty, binding.line);
        }
        let actual = self.infer_expr(binding.value, env, scope);
        let empty_tp = BTreeSet::new();
        let declared = binding
            .ty
            .map(|t| lower_sound_ty_ctx(t, &self.enums, &self.records, &empty_tp));
        // Inline limits retain their runtime F005 check for computed integers.
        let runtime_range = matches!(binding.ty, Some(TypeExpr::Limits { .. }))
            && matches!(actual, SoundTy::Int(..))
            && !matches!(binding.value, Expr::Int { .. } | Expr::Unary { .. });
        if let Some(exp) = &declared
            && !(runtime_range && matches!(exp, SoundTy::Int(..)))
        {
            self.check_declared_type(
                binding.is_mut,
                binding.value,
                &actual,
                exp,
                binding.line,
                "`let` binding",
            );
        }
        if let Pattern::Ident(name) = binding.pat {
            let ty = match declared {
                None if binding.is_mut && matches!(actual, SoundTy::Int(_, _)) => {
                    SoundTy::Int(None, None)
                }
                _ => declared.unwrap_or(actual),
            };
            env.insert(name.clone(), ty);
        }
    }

    fn check_declared_type(
        &mut self,
        is_mut: bool,
        value: &Expr,
        actual: &SoundTy,
        exp: &SoundTy,
        line: usize,
        ctx: &str,
    ) {
        // Static multi-dimensional array literal shape check (S-TYP-35)
        if let SoundTy::Array(_, exp_shape) = exp
            && let Some(lit_dims) = infer_list_literal_shape(value)
            && !shape_matches_dims(exp_shape, &lit_dims)
        {
            self.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                "array literal shape does not match declared array dimensions",
                "Every fixed axis length must match the declared shape.",
                "Adjust the literal elements or declared array shape.",
            ));
        }
        let compatible_integer = matches!((actual, exp), (SoundTy::Int(_, _), SoundTy::Int(_, _)))
            && is_type_compatible(actual, exp, false);
        let is_literal_mut_list = is_mut
            && matches!(
                (actual, exp),
                (SoundTy::List(a), SoundTy::List(e))
                    if matches!((a.as_ref(), e.as_ref()), (SoundTy::Int(_, _), SoundTy::Int(_, _)))
            );
        let is_array_literal =
            matches!(exp, SoundTy::Array(_, _)) && matches!(actual, SoundTy::List(_));
        let is_record_with_defaults = check_record_literal_compat(actual, exp, &self.records);
        if matches!(actual, SoundTy::Result(_, _)) && !matches!(exp, SoundTy::Result(_, _)) {
            self.diags.push(Diagnostic::error(
                "E006",
                self.file,
                line,
                "fallible result used without `or` or `is`",
                "A `T or E` value must be handled before use.",
                "Handle the error with `or return`, `or default`, or `if x is`.",
            ));
        } else if !compatible_integer
            && !is_literal_mut_list
            && !is_array_literal
            && !is_record_with_defaults
            && !is_type_compatible(actual, exp, is_mut)
        {
            let (code, msg) = classify_type_mismatch(actual, exp, ctx);
            self.diags.push(Diagnostic::error(
                code,
                self.file,
                line,
                msg,
                format!(
                    "Expected `{}`, got `{}` (strict type and `mut` invariance apply).",
                    describe_sound_ty(exp),
                    describe_sound_ty(actual)
                ),
                "Convert the value explicitly or match the declared type.",
            ));
        }
    }

    fn check_enum_exhaustiveness(&mut self, block: &Block, env: &BTreeMap<String, SoundTy>) {
        // If the block ends with a fallback return statement, remaining variants are handled.
        if matches!(block.stmts.last(), Some(Stmt::Return { .. })) {
            return;
        }
        // Group top-level `if x is Enum.Variant` checks on enum variables.
        let mut handled: BTreeMap<(String, String), (usize, BTreeSet<String>)> = BTreeMap::new();
        for stmt in &block.stmts {
            if let Stmt::If {
                cond,
                else_branch,
                line,
                ..
            } = stmt
            {
                collect_enum_is_arms(cond, else_branch.as_ref(), *line, env, &mut handled);
            }
        }
        for ((var_name, enum_name), (line, seen)) in handled {
            if let Some(all_variants) = self.enums.get(&enum_name) {
                let missing: Vec<&String> = all_variants.difference(&seen).collect();
                if !missing.is_empty() {
                    let miss_list: Vec<&str> = missing.iter().map(|s| s.as_str()).collect();
                    self.diags.push(Diagnostic::error(
                        "E008",
                        self.file,
                        line,
                        format!(
                            "enum '{enum_name}' check on '{var_name}' misses: {}",
                            miss_list.join(", ")
                        ),
                        "Every variant of an enum must be handled.",
                        "Add if ... is branches for the missing enum variants.",
                    ));
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct LetBinding<'a> {
    is_mut: bool,
    pat: &'a Pattern,
    ty: Option<&'a TypeExpr>,
    value: &'a Expr,
    line: usize,
}

fn unwrap_export(item: &Item) -> &Item {
    match item {
        Item::Export { item, .. } => item.as_ref(),
        other => other,
    }
}

fn collect_enum_is_arms(
    cond: &Expr,
    else_branch: Option<&ElseBranch>,
    line: usize,
    env: &BTreeMap<String, SoundTy>,
    handled: &mut BTreeMap<(String, String), (usize, BTreeSet<String>)>,
) {
    if let Expr::Is {
        expr,
        target: IsTarget::Named { path, .. },
        ..
    } = cond
        && let Expr::Ident { name: var, .. } = expr.as_ref()
        && let Some(SoundTy::Enum(enum_name)) = env.get(var)
        && path.len() == 2
        && path[0] == *enum_name
    {
        let entry = handled
            .entry((var.clone(), enum_name.clone()))
            .or_insert_with(|| (line, BTreeSet::new()));
        entry.1.insert(path[1].clone());
    }
    if let Some(ElseBranch::ElseIf(inner)) = else_branch
        && let Stmt::If {
            cond: c2,
            else_branch: e2,
            line: l2,
            ..
        } = inner.as_ref()
    {
        collect_enum_is_arms(c2, e2.as_ref(), *l2, env, handled);
    }
}
