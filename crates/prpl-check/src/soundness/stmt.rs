use super::LocalBindings;
use super::types::{
    check_record_literal_compat, classify_type_mismatch, describe_sound_ty, is_type_compatible,
    lower_sound_ty_ctx, type_expr_short_name,
};
use super::{EvalScope, SoundFnSig, SoundRecordDef, SoundTy, SoundnessCtx};
use prpl_syntax::ast::{
    AssignOp, Block, ElseBranch, Expr, FnDecl, IsTarget, Item, Pattern, Program, Stmt, TypeDecl,
    TypeExpr,
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) enum BindingSite {
    Default,
    Local,
    Assign,
    Field,
}

impl BindingSite {
    fn label(self) -> &'static str {
        match self {
            Self::Local => "`let` binding",
            Self::Assign => "assignment",
            Self::Default => "parameter default",
            Self::Field => "field assignment",
        }
    }
}

impl<'a> SoundnessCtx<'a> {
    pub(super) fn new(program: &'a Program, file: &'a str) -> Self {
        Self::with_sources(program, prpl_syntax::origins::Sources::single(file))
    }

    pub(super) fn with_sources(
        program: &'a Program,
        sources: prpl_syntax::origins::Sources<'a>,
    ) -> Self {
        let mut ctx = Self {
            sources,
            fn_sources: BTreeMap::new(),
            words: None,
            declarations: prpl_syntax::aliases::declarations(program),
            file: sources.entry,
            field_query: None,
            enums: BTreeMap::new(),
            enum_payloads: BTreeMap::new(),
            records: BTreeMap::new(),
            fn_sigs: BTreeMap::new(),
            fn_decls: BTreeMap::new(),
            external_arities: BTreeMap::new(),
            used_std: BTreeSet::new(),
            standard_receivers: prpl_syntax::aliases::standard_receivers(program),
            current_ret: None,
            active_instantiations: BTreeSet::new(),
            stats: super::type_stats::TypeStats::new(sources.entry),
            diags: Vec::new(),
        };
        ctx.collect_imports_and_enums(program);
        ctx.collect_payloads_and_records(program);
        ctx.check_record_annotations(program);
        ctx.collect_fn_signatures(program);
        ctx
    }

    fn collect_imports_and_enums(&mut self, program: &Program) {
        for (item, file) in self.sources.items(program) {
            self.file = file;
            if let Item::Use { path, line, .. } = item
                && let Some(mod_name) = path.strip_prefix("std/")
            {
                if prpl_stdlib::lookup_std_module(path).is_some() {
                    self.used_std.insert(mod_name.to_owned());
                } else {
                    self.diags
                        .push(prpl_diag::modules::unknown_module(self.file, *line, path));
                }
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
        for (item, file) in self.sources.items(program) {
            self.file = file;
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
            self.register_simple_alias(td, base);
            return;
        };
        if fields.iter().any(|f| f.projected.is_some()) {
            self.register_simple_alias(td, base);
            return;
        }
        self.register_fields(td, fields);
    }

    fn register_simple_alias(&mut self, td: &TypeDecl, base: &TypeExpr) {
        if td.tparams.is_empty() {
            let ty = lower_sound_ty_ctx(base, &self.enums, &self.records, &BTreeSet::new());
            if matches!(
                ty,
                SoundTy::Text
                    | SoundTy::Bool
                    | SoundTy::Int(..)
                    | SoundTy::Float(_)
                    | SoundTy::List(_)
                    | SoundTy::Array(..)
                    | SoundTy::Optional(_)
                    | SoundTy::Decimal
                    | SoundTy::UInt64
                    | SoundTy::TextValue(_)
                    | SoundTy::BoolValue(_)
                    | SoundTy::Indexed { .. }
            ) {
                self.register_alias(td, ty);
            }
        }
    }

    fn register_fields(&mut self, td: &TypeDecl, fields: &[prpl_syntax::ast::RecordFieldDecl]) {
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
        for (item, file) in self.sources.items(program) {
            self.file = file;
            if let Item::ExternDecl(ex) = unwrap_export(item) {
                self.external_arities
                    .insert(ex.name.clone(), ex.params.len());
            }
            if let Item::FnDecl(fd) = unwrap_export(item) {
                let outer_stage = matches!(
                    item,
                    Item::Export { decorators, .. }
                        if decorators.iter().any(|d| d.name == "stage")
                );
                self.fn_sources
                    .entry(fd.name.clone())
                    .or_default()
                    .push(file);
                let sig = self.lower_fn_sig(fd, outer_stage);
                self.fn_sigs.entry(fd.name.clone()).or_default().push(sig);
                self.fn_decls
                    .entry(fd.name.clone())
                    .or_default()
                    .push(fd.clone());
            }
        }
    }

    fn lower_fn_sig(&self, fd: &FnDecl, outer_stage: bool) -> SoundFnSig {
        let tp_set: BTreeSet<String> = fd.tparams.iter().map(|t| t.name.clone()).collect();
        let params = fd
            .params
            .iter()
            .map(|p| (p.is_mut, self.parameter_type(p, &tp_set)))
            .collect();
        let mut ret = fd.ret.as_ref().map_or(SoundTy::Void, |r| {
            let ok = lower_sound_ty_ctx(&r.ok_ty, &self.enums, &self.records, &tp_set);
            if let Some(err) = &r.err_ty {
                SoundTy::Result(Box::new(ok), type_expr_short_name(err))
            } else {
                ok
            }
        });
        if (outer_stage || fd.decorators.iter().any(|d| d.name == "stage"))
            && !matches!(ret, SoundTy::Result(..))
        {
            ret = SoundTy::Result(Box::new(ret), "NodeError".to_owned());
        }
        (params, ret)
    }

    pub(super) fn run(&mut self, program: &Program) {
        self.check_declarations(program);
        let mut top_env = LocalBindings::default();
        let top_scope = EvalScope::new(false);
        let test_scope = EvalScope::new(true);
        // Pass 1: evaluate top-level statements (`let` constants) so sibling files can reference them.
        for (item, file) in self.sources.items(program) {
            self.file = file;
            match item {
                Item::Stmt(s) => self.check_stmt(s, &mut top_env, top_scope),
                Item::Export { item: inner, .. } => {
                    if let Item::Stmt(s) = inner.as_ref() {
                        self.check_stmt(s, &mut top_env, top_scope);
                    }
                }
                _ => {}
            }
        }
        // Pass 2: check functions, tests, and proofs with full top-level bindings in scope.
        for (item, file) in self.sources.items(program) {
            self.file = file;
            match item {
                Item::FnDecl(fd) => self.check_fn(fd, &top_env),
                Item::Export { item: inner, .. } => {
                    if let Item::FnDecl(fd) = inner.as_ref() {
                        self.check_fn(fd, &top_env);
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
        self.check_parameters(fd, &tp_set, &mut env);
        let ret_ty = fd.ret.as_ref().map_or(SoundTy::Void, |r| {
            let ok = lower_sound_ty_ctx(&r.ok_ty, &self.enums, &self.records, &tp_set);
            if let Some(err) = &r.err_ty {
                SoundTy::Result(Box::new(ok), type_expr_short_name(err))
            } else {
                ok
            }
        });
        let needs_value = fd.ret.as_ref().is_some_and(|r| !r.is_yield)
            && !matches!(&ret_ty, SoundTy::Void)
            && !matches!(&ret_ty, SoundTy::Result(ok, _) if **ok == SoundTy::Void);
        let prev_ret = self.enter_function_result(fd, ret_ty);
        self.check_block(&fd.body, &mut env, EvalScope::new(false));
        let exhaustive = self.check_enum_exhaustiveness(&fd.body, &env);
        if needs_value && exhaustive && !self.returns_on_all_paths(&fd.body, &env) {
            self.diags.push(prpl_diag::soundness::missing_return(
                self.file, fd.line, &fd.name,
            ));
        }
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
            Stmt::Yield { value, .. } => {
                let item = self.infer_expr(value, env, scope);
                scope.record_yield(item);
            }
            Stmt::Expr { expr, .. } | Stmt::Defer { expr, .. } => {
                let value = self.infer_expr(expr, env, scope);
                scope.forward_yields(expr, value);
            }
            Stmt::Return {
                value: Some(v),
                line,
            } => self.check_return_stmt(v, *line, env, scope),
            Stmt::Return { value: None, .. } if scope.returns.is_some() => {
                if let Some(output) = scope.returns {
                    output.observe(SoundTy::Void);
                }
            }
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
        if let Some(name) = crate::checker::assign_root_name(target)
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
        if actual == SoundTy::Void {
            self.diags
                .push(prpl_diag::soundness::void_value(self.file, line));
        }
        if let Expr::Ident { name, .. } = target
            && let Some(declared) = env.get(name)
            && !(env.limits(name).is_some() && computed_integer(value, &actual, declared, op))
        {
            self.check_declared_type(false, value, &actual, declared, line, BindingSite::Assign);
        }
        if let Some(declared) = self.store_type(target, env, scope) {
            self.check_declared_type(false, value, &actual, &declared, line, BindingSite::Field);
        }
        env.present.write(target);
        if actual == SoundTy::Void {
            self.diags
                .push(prpl_diag::soundness::void_value(self.file, line));
        }
        if let Expr::Ident { name, .. } = target {
            env.closures.remove(name);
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
        let mut got = self.infer_expr(value, env, scope);
        if let Some(returns) = scope.returns {
            returns.observe(got.clone());
        }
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
            super::indexed::specialize(value, &mut got, exp_ok);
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
            if super::arrays::Dimensions::rigid(exp_ok).check(
                value,
                &got,
                (false, exp_ok),
                self.file,
                line,
                &mut self.diags,
            ) {
                return;
            }
            if requires_return_check(exp_ok, &got) && !self.return_compatible(&got, exp_ok) {
                // Plain integers are checked in both passes. Use the same error there
                // so the merger keeps one occurrence. Refined returns have their own explanation.
                let mismatch = if matches!(exp_ok, SoundTy::Int(None, None)) {
                    prpl_diag::statements::return_type_mismatch
                } else {
                    prpl_diag::soundness::return_mismatch
                };
                self.diags.push(mismatch(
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

    fn return_compatible(&self, got: &SoundTy, expected: &SoundTy) -> bool {
        matches!(got, SoundTy::Generic(_))
            || is_type_compatible(got, expected, false)
            || check_record_literal_compat(got, expected, &self.records)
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
        then_env.assume(cond, true);
        self.check_block(then_block, &mut then_env, scope);
        env.present.intersect(&then_env.present);
        self.apply_early_exit_narrowing(cond, then_block, env);
        if let Some(eb) = else_branch {
            let mut else_env = env.clone();
            else_env.assume(cond, false);
            match eb {
                ElseBranch::Block(b) => self.check_block(b, &mut else_env, scope),
                ElseBranch::ElseIf(inner) => self.check_stmt(inner, &mut else_env, scope),
            }
            env.present.intersect(&else_env.present);
        }
    }

    fn apply_early_exit_narrowing(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        env: &mut LocalBindings,
    ) {
        let then_exits = then_block.stmts.iter().any(|s| {
            matches!(
                s,
                Stmt::Return { .. } | Stmt::Exit { .. } | Stmt::Stop { .. } | Stmt::Skip { .. }
            )
        });
        if !then_exits {
            return;
        }
        env.assume(cond, false);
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
            (IsTarget::Named { path, .. }, SoundTy::Result(inner, err_name))
                if self.error_handled_by(env, name, path, &err_name) =>
            {
                env.bindings.insert(name.clone(), *inner);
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
        let mut declared = binding
            .ty
            .map(|ty| lower_sound_ty_ctx(ty, &self.enums, &self.records, &BTreeSet::new()));
        let mut actual = self.infer_expected(binding.value, declared.as_ref(), env, scope);
        self.check_let_specials(&binding, &actual);
        let lookup = |name: &str| self.declarations.get(name).copied();
        let merged = prpl_syntax::record_ranges::merged_ranges(binding.value, binding.ty, lookup);
        if merged.is_empty() {
            let guards =
                prpl_syntax::record_ranges::field_guards(binding.value, binding.ty, lookup);
            refine_guarded_fields(&mut actual, &guards);
        } else {
            refine_merged(&mut actual, Some(binding.value), &merged, 0);
        }
        let limits = binding.ty.and_then(|ty| {
            prpl_syntax::aliases::binding_limits(ty, |name| self.declarations.get(name).copied())
        });
        if let Some(exp) = &mut declared
            && !(matches!(binding.pat, Pattern::Ident(_))
                && limits.is_some()
                && computed_integer(binding.value, &actual, exp, AssignOp::Set))
        {
            let dims = self.check_declared_type(
                binding.is_mut,
                binding.value,
                &actual,
                exp,
                binding.line,
                BindingSite::Local,
            );
            dims.resolve(exp);
        }
        let ty = match declared {
            None if binding.is_mut => super::indexed::mutable_type(binding.value, actual),
            _ => declared.unwrap_or(actual),
        };
        if !binding.is_mut
            && binding.ty.is_none()
            && let Pattern::Ident(name) = binding.pat
            && let Some(f) = super::callbacks::Closure::capture(binding.value, env)
        {
            env.insert(name.clone(), ty);
            env.closures.insert(name.clone(), f);
        } else if let (Pattern::Ident(name), Some(limits)) = (binding.pat, limits) {
            env.insert_bounded(name.clone(), ty, limits);
        } else {
            super::patterns::bind_pattern(env, binding.pat, ty);
        }
        if binding.is_mut {
            env.make_writable(binding.pat);
        }
    }

    fn check_let_specials(&mut self, binding: &LetBinding<'_>, actual: &SoundTy) {
        if *actual == SoundTy::Void {
            self.diags
                .push(prpl_diag::soundness::void_value(self.file, binding.line));
        }
        if is_char_annotation(binding.ty) && invalid_char_literal(binding.value) {
            self.diags
                .push(prpl_diag::soundness::invalid_char(self.file, binding.line));
        }
    }

    pub(super) fn check_declared_type(
        &mut self,
        is_mut: bool,
        value: &Expr,
        actual: &SoundTy,
        exp: &SoundTy,
        line: usize,
        ctx: BindingSite,
    ) -> super::arrays::Dimensions {
        let actual = super::indexed::contextual(value, actual, exp);
        let actual = actual.as_ref();
        let is_mut = is_mut
            && !matches!(
                (value, exp),
                (_, SoundTy::Optional(_))
                    | (Expr::Record { .. }, SoundTy::Indexed { .. })
                    | (Expr::Str { .. }, SoundTy::Text)
                    | (Expr::Bool { .. }, SoundTy::Bool)
            );
        let mut dims = if matches!(ctx, BindingSite::Local) {
            super::arrays::Dimensions::guarded_binding()
        } else {
            super::arrays::Dimensions::rigid(exp)
        };
        if dims.check(
            value,
            actual,
            (is_mut, exp),
            self.file,
            line,
            &mut self.diags,
        ) {
            return dims;
        }
        let compatible_integer = matches!((actual, exp), (SoundTy::Int(_, _), SoundTy::Int(_, _)))
            && is_type_compatible(actual, exp, false);
        let compatible_integer_list = is_mut
            && matches!(
                (actual, exp),
                (SoundTy::List(a), SoundTy::List(e))
                    if matches!((a.as_ref(), e.as_ref()), (SoundTy::Int(_, _), SoundTy::Int(_, _))) && is_type_compatible(a, e, false)
            );
        let is_record_with_defaults = check_record_literal_compat(actual, exp, &self.records);
        if matches!(actual, SoundTy::Result(_, _)) && !matches!(exp, SoundTy::Result(_, _)) {
            self.diags
                .push(prpl_diag::soundness::unhandled_fallible_value(
                    self.file, line,
                ));
        } else if !compatible_integer
            && !compatible_integer_list
            && !is_record_with_defaults
            && !is_type_compatible(actual, exp, is_mut)
        {
            let (code, msg) = classify_type_mismatch(actual, exp, ctx.label());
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
        dims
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

fn requires_return_check(expected: &SoundTy, actual: &SoundTy) -> bool {
    // Preserve existing block returns such as mem.limit while the block's
    // success type is unknown. A known optional integer needs unwrapping.
    if matches!(expected, SoundTy::Int(None, None))
        && matches!(actual, SoundTy::Result(inner, _) if **inner == SoundTy::Unknown)
    {
        return false;
    }
    // Float unit mismatches are reported by `return_unit` (E012).
    if matches!((expected, actual), (SoundTy::Float(u2), SoundTy::Float(u1)) if u1 != u2) {
        return false;
    }
    !matches!(
        expected,
        SoundTy::Unknown | SoundTy::Any | SoundTy::Generic(_)
    )
}

fn is_char_annotation(ty: Option<&TypeExpr>) -> bool {
    matches!(
        ty,
        Some(TypeExpr::Named { path, args })
            if args.is_empty() && path.last().map(String::as_str) == Some(prpl_constants::types::CHAR)
    )
}

fn invalid_char_literal(expr: &Expr) -> bool {
    let Expr::Str { parts, .. } = expr else {
        return false;
    };
    let mut text = String::new();
    for part in parts {
        match part {
            prpl_syntax::ast::StrPart::Literal(s) => text.push_str(s),
            prpl_syntax::ast::StrPart::Interp(_) => return false,
        }
    }
    text.chars().count() != 1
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

// A spread validates the surviving fields as one record before binding it.
// Follow the finite inferred value, even if the validation graph is recursive.
fn refine_merged(
    actual: &mut SoundTy,
    source: Option<&Expr>,
    rules: &[prpl_syntax::record_ranges::MergedRange],
    node: usize,
) {
    use prpl_syntax::record_ranges::MergedRange;
    match &rules[node] {
        MergedRange::Integer { lo, hi, .. } => {
            if source.is_none() || matches!(actual, SoundTy::Int(None, None)) {
                *actual = SoundTy::Int(Some(*lo), Some(*hi));
            }
        }
        MergedRange::Record(edges) => {
            let SoundTy::Record { fields, .. } = actual else {
                return;
            };
            for edge in edges {
                if let Some(field) = fields.get_mut(&edge.name) {
                    let value = source.and_then(|expr| explicit_field(expr, &edge.name));
                    refine_merged(field, value, rules, edge.target);
                }
            }
        }
    }
}

fn explicit_field<'a>(expr: &'a Expr, key: &str) -> Option<&'a Expr> {
    use prpl_syntax::ast::RecordFieldInit;
    let Expr::Record { fields, .. } = expr else {
        return None;
    };
    for field in fields.iter().rev() {
        match field {
            RecordFieldInit::Field { name, value } if name == key => return Some(value),
            RecordFieldInit::Spread(_) => break,
            RecordFieldInit::Field { .. } => {}
        }
    }
    None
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
