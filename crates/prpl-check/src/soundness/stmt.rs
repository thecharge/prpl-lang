use super::LocalBindings;
use super::types::{
    check_record_literal_compat, classify_type_mismatch, describe_sound_ty,
    infer_list_literal_shape, is_type_compatible, lower_sound_ty_ctx, shape_matches_dims,
    type_expr_short_name,
};
use super::{EvalScope, SoundFnSig, SoundRecordDef, SoundTy, SoundnessCtx};
use prpl_syntax::ast::{
    AssignOp, Block, ElseBranch, Expr, FnDecl, IsTarget, Item, Pattern, Program, Stmt, TypeDecl,
    TypeExpr,
};
use std::collections::{BTreeMap, BTreeSet};

impl<'a> SoundnessCtx<'a> {
    pub(super) fn new(program: &'a Program, file: &'a str) -> Self {
        let mut ctx = Self {
            declarations: prpl_syntax::aliases::declarations(program),
            file,
            field_query: None,
            enums: BTreeMap::new(),
            enum_payloads: BTreeMap::new(),
            records: BTreeMap::new(),
            fn_sigs: BTreeMap::new(),
            fn_decls: BTreeMap::new(),
            used_std: BTreeSet::new(),
            current_ret: None,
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
                    self.diags.push(prpl_diag::soundness::unknown_union_member(
                        self.file,
                        td.line,
                        &path.join("."),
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
            self.diags
                .push(prpl_diag::soundness::duplicate_type_parameter(
                    self.file, td.line, &td.name,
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
        let mut top_env = LocalBindings::default();
        let top_scope = EvalScope::new(false);
        let test_scope = EvalScope::new(true);
        for item in &program.items {
            match item {
                Item::FnDecl(fd) => self.check_fn(fd, &top_env),
                Item::Export { item: inner, .. } => {
                    if let Item::FnDecl(fd) = inner.as_ref() {
                        self.check_fn(fd, &top_env);
                    } else if let Item::Stmt(s) = inner.as_ref() {
                        self.check_stmt(s, &mut top_env, top_scope);
                    }
                }
                Item::TestDecl(td) => {
                    let mut env = LocalBindings::default();
                    if let Some((pattern, rows)) = &td.for_each {
                        let element = match self.infer_expr(rows, &env, test_scope) {
                            SoundTy::List(inner) => *inner,
                            SoundTy::Text => SoundTy::Text,
                            _ => SoundTy::Unknown,
                        };
                        super::patterns::bind_pattern(&mut env, pattern, element);
                    }
                    self.check_block(&td.body, &mut env, test_scope);
                }
                Item::ProveDecl(pd) => {
                    let mut env = LocalBindings::default();
                    self.check_block(
                        &pd.body,
                        &mut env,
                        EvalScope {
                            proof: true,
                            ..test_scope
                        },
                    );
                }
                Item::Stmt(s) => self.check_stmt(s, &mut top_env, top_scope),
                _ => {}
            }
        }
    }

    pub(super) fn enter_function_result(
        &mut self,
        fd: &FnDecl,
        ty: SoundTy,
    ) -> Option<(SoundTy, bool)> {
        let guarded =
            prpl_syntax::aliases::return_limits(fd, |name| self.declarations.get(name).copied())
                .is_some();
        self.current_ret.replace((ty, guarded))
    }

    fn check_fn(&mut self, fd: &FnDecl, outer: &LocalBindings) {
        let tp_set: BTreeSet<String> = fd.tparams.iter().map(|t| t.name.clone()).collect();
        let mut env = outer.clone();
        for p in &fd.params {
            if let Pattern::Ident(name) = &p.pat {
                let ty = lower_sound_ty_ctx(&p.ty, &self.enums, &self.records, &tp_set);
                if let Some((_, limits)) =
                    prpl_syntax::aliases::parameter_limits(p, |n| self.declarations.get(n).copied())
                {
                    env.insert_bounded(name.clone(), ty, limits);
                } else {
                    env.insert(name.clone(), ty);
                }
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
        let prev_ret = self.enter_function_result(fd, ret_ty);
        self.check_block(&fd.body, &mut env, EvalScope::new(false));
        self.check_enum_exhaustiveness(&fd.body, &env);
        self.current_ret = prev_ret;
    }

    pub(super) fn check_block(
        &mut self,
        block: &Block,
        env: &mut LocalBindings,
        scope: EvalScope<'_>,
    ) {
        for stmt in &block.stmts {
            self.check_stmt(stmt, env, scope);
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt, env: &mut LocalBindings, scope: EvalScope<'_>) {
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
            Stmt::Return { value: None, line }
                if matches!(self.current_ret, Some((SoundTy::Bool, _))) =>
            {
                self.diags
                    .push(prpl_diag::statements::return_type(self.file, *line));
            }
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
        env: &mut LocalBindings,
        scope: EvalScope<'_>,
    ) {
        if let Expr::Ident { name, .. } = target
            && let Some(outer) = scope.cap_outer
            && outer.contains(name)
        {
            self.diags
                .push(prpl_diag::soundness::outer_write(self.file, line, name));
        }
        // `x op= v` has the same type and unit rules as `x = x op v` (Gap 23).
        let actual = match op.binary() {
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
            && let Some(declared) = env.get(name)
            && !(env.limits(name).is_some() && computed_integer(value, &actual, declared, op))
        {
            self.check_declared_type(false, value, &actual, declared, line, "assignment");
        }
        if let Expr::Ident { name, .. } = target {
            env.handled.remove(name);
        }
    }

    fn check_return_stmt(
        &mut self,
        value: &Expr,
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) {
        let got = self.infer_expr(value, env, scope);
        if let Some((expected, guarded)) = &self.current_ret {
            if *guarded && computed_integer(value, &got, expected, AssignOp::Set) {
                return;
            }
            let Some(exp_ok) =
                success_return_type(expected, &got, self.file, line, &mut self.diags)
            else {
                return;
            };
            // T is fixed by the caller. A concrete value cannot satisfy every T.
            if matches!(exp_ok, SoundTy::Generic(_))
                && !matches!(got, SoundTy::Unknown)
                && &got != exp_ok
            {
                self.diags
                    .push(prpl_diag::soundness::generic_return_mismatch(
                        self.file,
                        line,
                        &describe_sound_ty(exp_ok),
                        &describe_sound_ty(&got),
                    ));
            }
            if requires_return_check(exp_ok)
                && !matches!(&got, SoundTy::Generic(_))
                && !is_type_compatible(&got, exp_ok, false)
                && !check_record_literal_compat(&got, exp_ok, &self.records)
            {
                self.diags.push(prpl_diag::soundness::return_mismatch(
                    self.file,
                    line,
                    &describe_sound_ty(exp_ok),
                    &describe_sound_ty(&got),
                ));
            }
            if let (SoundTy::Float(u1), SoundTy::Float(u2)) = (&got, exp_ok)
                && u1 != u2
            {
                self.diags.push(prpl_diag::soundness::return_unit(
                    self.file,
                    line,
                    &u1.format_canonical(),
                    &u2.format_canonical(),
                ));
            }
        }
    }

    fn check_if_stmt(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&ElseBranch>,
        env: &mut LocalBindings,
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
        env: &mut LocalBindings,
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
            (IsTarget::Named { path, .. }, SoundTy::Result(inner, err_name))
                if self.error_handled_by(env, name, path, &err_name) =>
            {
                env.insert(name.clone(), *inner);
            }
            _ => {}
        }
    }

    fn error_handled_by(
        &self,
        env: &mut LocalBindings,
        name: &str,
        path: &[String],
        error_name: &str,
    ) -> bool {
        match path {
            [tested] => tested == error_name,
            [tested, variant] if tested == error_name => {
                let handled = env.handled.entry(name.to_owned()).or_default();
                handled.insert(variant.clone());
                self.enums
                    .get(error_name)
                    .is_some_and(|variants| variants.is_subset(handled))
            }
            _ => false,
        }
    }

    fn check_let_stmt(
        &mut self,
        binding: LetBinding<'_>,
        env: &mut LocalBindings,
        scope: EvalScope<'_>,
    ) {
        if let Some(ty) = binding.ty {
            self.check_record_args(ty, binding.line);
        }
        let mut actual = self.infer_expr(binding.value, env, scope);
        let guards = prpl_syntax::record_ranges::field_guards(binding.value, binding.ty, |name| {
            self.declarations.get(name).copied()
        });
        refine_guarded_fields(&mut actual, &guards);
        let empty_tp = BTreeSet::new();
        let declared = binding
            .ty
            .map(|t| lower_sound_ty_ctx(t, &self.enums, &self.records, &empty_tp));
        let limits = binding.ty.and_then(|ty| {
            prpl_syntax::aliases::binding_limits(ty, |name| self.declarations.get(name).copied())
        });
        if let Some(exp) = &declared
            && !(matches!(binding.pat, Pattern::Ident(_))
                && limits.is_some()
                && computed_integer(binding.value, &actual, exp, AssignOp::Set))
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
        let ty = match declared {
            None if binding.is_mut && matches!(actual, SoundTy::Int(_, _)) => {
                SoundTy::Int(None, None)
            }
            _ => declared.unwrap_or(actual),
        };
        if let (Pattern::Ident(name), Some(limits)) = (binding.pat, limits) {
            env.insert_bounded(name.clone(), ty, limits);
        } else {
            super::patterns::bind_pattern(env, binding.pat, ty);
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
            self.diags
                .push(prpl_diag::soundness::array_literal_shape(self.file, line));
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
            self.diags
                .push(prpl_diag::soundness::unhandled_fallible_value(
                    self.file, line,
                ));
        } else if !compatible_integer
            && !is_literal_mut_list
            && !is_array_literal
            && !is_record_with_defaults
            && !is_type_compatible(actual, exp, is_mut)
        {
            let (code, msg) = classify_type_mismatch(actual, exp, ctx);
            self.diags.push(
                prpl_diag::soundness::assignment_type(
                    self.file,
                    line,
                    msg,
                    &describe_sound_ty(exp),
                    &describe_sound_ty(actual),
                    code,
                )
                .with_span(value.name_span()),
            );
        }
    }

    fn check_enum_exhaustiveness(&mut self, block: &Block, env: &LocalBindings) {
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
                    self.diags.push(prpl_diag::soundness::missing_variants(
                        self.file,
                        line,
                        &enum_name,
                        &var_name,
                        &miss_list.join(", "),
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
    env: &LocalBindings,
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

pub(super) fn computed_integer(
    value: &Expr,
    actual: &SoundTy,
    expected: &SoundTy,
    op: AssignOp,
) -> bool {
    if !matches!((actual, expected), (SoundTy::Int(..), SoundTy::Int(..))) {
        return false;
    }
    let literal = matches!(value, Expr::Int { .. })
        || matches!(value, Expr::Unary { expr, .. } if matches!(expr.as_ref(), Expr::Int { .. }));
    op != AssignOp::Set || !literal
}

fn requires_return_check(expected: &SoundTy) -> bool {
    matches!(
        expected,
        SoundTy::Int(Some(_), _)
            | SoundTy::Int(_, Some(_))
            | SoundTy::Text
            | SoundTy::Bool
            | SoundTy::Null
            | SoundTy::Record { .. }
            | SoundTy::Union(_)
            | SoundTy::AppliedRecord(..)
    )
}

fn success_return_type<'a>(
    expected: &'a SoundTy,
    got: &SoundTy,
    file: &str,
    line: usize,
    diagnostics: &mut Vec<prpl_diag::Diagnostic>,
) -> Option<&'a SoundTy> {
    let SoundTy::Result(ok, err) = expected else {
        return Some(expected);
    };
    match got {
        SoundTy::Enum(name) if name == err => None,
        SoundTy::Result(value, name) => {
            if name != err || !is_type_compatible(value, ok, false) {
                diagnostics.push(prpl_diag::soundness::forwarded_result(
                    file,
                    line,
                    &describe_sound_ty(expected),
                    &describe_sound_ty(got),
                ));
            }
            None
        }
        _ => Some(ok),
    }
}

fn refine_guarded_fields(actual: &mut SoundTy, guards: &prpl_syntax::record_ranges::FieldGuards) {
    use prpl_syntax::record_ranges::FieldCheck;
    let SoundTy::Record { fields, .. } = actual else {
        return;
    };
    for guard in guards.values() {
        let Some(field) = fields.get_mut(&guard.name) else {
            continue;
        };
        match &guard.check {
            FieldCheck::Record(children) => refine_guarded_fields(field, children),
            FieldCheck::Integer(limits) if matches!(field, SoundTy::Int(..)) => {
                if let Some((lo, hi)) = prpl_syntax::aliases::integer_endpoints(limits) {
                    *field = SoundTy::Int(Some(lo), Some(hi));
                }
            }
            FieldCheck::Integer(_) => {}
        }
    }
}
