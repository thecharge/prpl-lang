//! Statement, pattern, loop, and `mem.limit` lowering for [`LowerCtx`].

use super::{
    LowerCtx, collect_pattern_names, extract_plain_str, extract_type_limits, type_expr_to_ty,
};
use crate::{PirExpr, PirListPatItem, PirPattern, PirPrintPart, PirRecPatField, PirStmt};
use prpl_syntax::ast::{
    AssignOp, Block, CapSpec, ElseBranch, Expr, ForKind, IndexItem, IsTarget, LambdaBody,
    ListPatItem, OrAction, Pattern, RecPatField, Stmt, StrPart, TypeExpr,
};
use prpl_syntax::range_guard::{Guard, Scalar};
use prpl_types::Ty;

impl LowerCtx<'_> {
    pub(super) fn lower_block(&mut self, block: &Block) -> Vec<PirStmt> {
        let outer = self.vars.clone();
        let outer_validated = self.validated_types.clone();
        let mut stmts = Vec::with_capacity(block.stmts.len());
        for s in &block.stmts {
            self.lower_stmt_into(s, &mut stmts);
        }
        self.vars = outer;
        self.validated_types = outer_validated;
        stmts
    }

    fn lower_stmt_into(&mut self, stmt: &Stmt, out: &mut Vec<PirStmt>) {
        let lowered = self.lower_stmt(stmt);
        let post_check = match (&lowered, stmt) {
            (PirStmt::AssignTarget { target, line, .. }, Stmt::Assign { .. }) => {
                self.assign_target_post_check(target, *line)
            }
            _ => None,
        };
        out.push(lowered);
        if let Some(check_stmt) = post_check {
            out.push(check_stmt);
        }
    }

    fn assign_target_post_check(&mut self, target: &PirExpr, line: usize) -> Option<PirStmt> {
        let mut root = target;
        while let PirExpr::Index { base, .. } = root {
            root = base;
        }
        let PirExpr::Var(name, ty) = root else {
            return None;
        };
        let (check_ty, _) = self.validated_types.get(name)?.clone();
        let expr = self.check_type_expr(
            PirExpr::Var(name.clone(), ty.clone()),
            &check_ty,
            false,
            line,
        );
        Some(PirStmt::Expr(expr))
    }

    pub(super) fn lower_function_block(
        &mut self,
        block: &Block,
        limits: Option<crate::PirLimits>,
        guard: Option<(Guard, bool)>,
        yield_guard: Option<Guard>,
    ) -> Vec<PirStmt> {
        let outer = std::mem::replace(&mut self.return_limits, limits);
        let outer_guard = std::mem::replace(&mut self.return_guard, guard);
        let outer_yield = std::mem::replace(&mut self.yield_guard, yield_guard);
        let body = self.lower_block(block);
        self.return_limits = outer;
        self.return_guard = outer_guard;
        self.yield_guard = outer_yield;
        body
    }

    pub(super) fn lower_return_value(&mut self, value: &Expr, line: usize) -> PirExpr {
        let expr = self.lower_expr(value).0;
        if let Some((ret_ty, fallible)) = self.return_check_ty.clone() {
            return if self.expr_already_validated(value, &ret_ty) {
                expr
            } else {
                self.check_type_expr(expr, &ret_ty, fallible, line)
            };
        }
        if let Some((guard, fallible)) = &self.return_guard {
            return checked_contract(expr, guard.clone(), *fallible, line);
        }
        match self.return_limits.clone() {
            Some(limits) => checked_range(expr, limits, Scalar::Int, line),
            None => expr,
        }
    }

    pub(super) fn lower_stmt(&mut self, stmt: &Stmt) -> PirStmt {
        match stmt {
            Stmt::Let {
                pat,
                is_mut,
                ty,
                value,
                line,
                ..
            } => self.lower_let(pat, ty.as_ref(), value, *line, *is_mut),
            Stmt::Assign {
                target,
                op,
                value,
                line,
            } => self.lower_assignment(target, *op, value, *line),
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => self.lower_if(cond, then_block, else_branch.as_ref()),
            Stmt::Return { value, line } => {
                PirStmt::Return(value.as_ref().map(|e| self.lower_return_value(e, *line)))
            }
            Stmt::Defer { expr, .. } => PirStmt::Defer(self.lower_expr(expr).0),
            Stmt::Yield { value, line } => {
                let expr = self.lower_expr(value).0;
                let checked = if let Some(yield_ty) = self.yield_check_ty.clone() {
                    if self.expr_already_validated(value, &yield_ty) {
                        expr
                    } else {
                        self.check_type_expr(expr, &yield_ty, false, *line)
                    }
                } else {
                    match &self.yield_guard {
                        Some(plan) => checked_contract(expr, plan.clone(), false, *line),
                        None => expr,
                    }
                };
                PirStmt::Yield(checked)
            }
            Stmt::Skip { .. } => PirStmt::Skip,
            Stmt::Stop { .. } => PirStmt::Stop,
            Stmt::Exit { message, .. } => {
                PirStmt::Exit(message.as_ref().map(|message| self.lower_expr(message).0))
            }
            Stmt::Expr { expr, line } => self.lower_expr_stmt(expr, *line),
        }
    }

    fn lower_assignment(
        &mut self,
        target: &Expr,
        op: AssignOp,
        value: &Expr,
        line: usize,
    ) -> PirStmt {
        let (rhs, _) = self.lower_expr(value);
        let Expr::Ident { name, .. } = target else {
            let target = self.lower_store_target(target);
            let mut root = &target;
            while let PirExpr::Index { base, .. } = root {
                root = base;
            }
            let contract = match root {
                PirExpr::Var(name, _) => self.vars.record(name).cloned(),
                _ => None,
            };
            let guard = match root {
                PirExpr::Var(name, _) => self.vars.guard(name).cloned(),
                _ => None,
            };
            return PirStmt::AssignTarget {
                guard,
                contract,
                line,
                target,
                op,
                value: rhs,
            };
        };
        let ty = self.vars.get(name).cloned().unwrap_or(Ty::Unknown);
        let guard = self.vars.guard(name).cloned();
        let limits = self.vars.limits(name).and_then(scalar_limits);
        let check_ty = self.validated_types.get(name).map(|(t, _)| t.clone());
        if limits.is_none() && guard.is_none() && check_ty.is_none() {
            return PirStmt::Assign {
                ty,
                line,
                name: name.clone(),
                op,
                value: rhs,
            };
        }
        let result = if let Some(bin) = op.binary() {
            let (left, ty) = self.lower_expr(target);
            PirExpr::Binary {
                op: bin,
                left: Box::new(left),
                right: Box::new(rhs),
                ty,
                line,
            }
        } else {
            rhs
        };
        let value = if let Some(cty) = check_ty {
            if op == AssignOp::Set && self.expr_already_validated(value, &cty) {
                result
            } else {
                self.check_type_expr(result, &cty, false, line)
            }
        } else {
            match (limits, guard) {
                (Some((limits, scalar)), _) => checked_range(result, limits, scalar, line),
                (_, Some(guard)) => checked_assignment(name, result, &guard, line),
                _ => result,
            }
        };
        PirStmt::Assign {
            ty,
            line,
            name: name.clone(),
            op: AssignOp::Set,
            value,
        }
    }

    fn lower_store_target(&mut self, target: &Expr) -> PirExpr {
        let (value, index, line) = match target {
            Expr::Field {
                value, field, line, ..
            } => (value, PirExpr::Text(field.clone()), *line),
            Expr::Index {
                value,
                indices,
                line,
            } => {
                let [IndexItem::Single(key)] = indices.as_slice() else {
                    return self.lower_expr(target).0;
                };
                (value, self.lower_expr(key).0, *line)
            }
            _ => return self.lower_expr(target).0,
        };
        PirExpr::Index {
            line,
            base: Box::new(self.lower_store_target(value)),
            index: Box::new(index),
            ty: Ty::Unknown,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn bind_named(
        &mut self,
        name: &str,
        ann: Option<&TypeExpr>,
        value: &Expr,
        line: usize,
        mut expr: PirExpr,
        inferred: Ty,
        mutable: bool,
    ) -> (PirExpr, Ty) {
        let has_check = ann.is_some_and(|t| self.has_check(t));
        let limits = binding_scalar_limits(&self.declarations, ann, has_check);
        let guard = match ann {
            _ if limits.is_some() || has_check => None,
            Some(t) => Guard::compile(t, |key| self.declarations.get(key).copied()),
            None => self.inferred_guard(value),
        };
        let narrow = ann.map_or_else(|| self.operand_bits(value), |t| self.declared_bits(t));
        let wide = narrow.filter(|f| f.needs_word());
        let ty = match narrow {
            Some(_) if wide.is_some() => Ty::Unknown,
            Some(_) => Ty::Int,
            None => limits.or(ann).map_or(inferred, type_expr_to_ty),
        };
        if let Some(format) = wide.filter(|_| ann.is_some()) {
            expr = word_binding(format, value, expr, line);
        }
        expr = self.apply_named_binding_contract(
            name, ann, value, line, expr, &ty, has_check, limits, narrow, mutable,
        );
        expr = self.guard_binding(name, ann, guard, wide.is_some(), expr, line);
        (expr, ty)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_named_binding_contract(
        &mut self,
        name: &str,
        ann: Option<&TypeExpr>,
        value: &Expr,
        line: usize,
        mut expr: PirExpr,
        ty: &Ty,
        has_check: bool,
        limits: Option<&TypeExpr>,
        narrow: Option<prpl_syntax::bitwise::IntFormat>,
        mutable: bool,
    ) -> PirExpr {
        if let Some(annotation) = ann.filter(|_| has_check) {
            if !self.expr_already_validated(value, annotation) {
                expr = self.check_type_expr(expr, annotation, false, line);
            }
            self.vars.insert(name.to_owned(), ty.clone());
            self.record_validated_type(name, annotation, mutable);
            return expr;
        }
        if let Some(annotation) = limits
            && let Some((bounds, scalar)) = scalar_limits(annotation)
        {
            self.vars
                .insert_bounded(name.to_owned(), ty.clone(), annotation);
            return checked_range(expr, bounds, scalar, line);
        }
        if let Some(bits) = narrow {
            self.vars.insert_narrow(name.to_owned(), ty.clone(), bits);
        } else if let Some(contract) = ann.and_then(|annotation| {
            prpl_syntax::record_contract::RecordContract::resolve(annotation, |name| {
                self.declarations.get(name).copied()
            })
        }) {
            self.vars
                .insert_record(name.to_owned(), ty.clone(), contract);
        } else {
            self.vars.insert(name.to_owned(), ty.clone());
        }
        expr
    }

    fn guard_binding(
        &mut self,
        name: &str,
        ann: Option<&TypeExpr>,
        guard: Option<Guard>,
        bound_word: bool,
        mut expr: PirExpr,
        line: usize,
    ) -> PirExpr {
        if let Some(annotation) = ann {
            self.vars
                .container_bits(name, annotation, |key| self.declarations.get(key).copied());
        }
        if let Some(guard) = guard {
            if ann.is_some() && !(bound_word && guard.is_word()) {
                expr = checked_contract(expr, guard.clone(), false, line);
            }
            self.vars.set_guard(name, guard);
        }
        expr
    }

    fn lower_let(
        &mut self,
        pat: &Pattern,
        ann: Option<&TypeExpr>,
        value: &Expr,
        line: usize,
        mutable: bool,
    ) -> PirStmt {
        let guards = prpl_syntax::record_ranges::field_guards(value, ann, |name| {
            self.declarations.get(name).copied()
        });
        let ranges = prpl_syntax::record_ranges::merged_ranges(value, ann, |name| {
            self.declarations.get(name).copied()
        });
        if let Pattern::Ident(name) = pat {
            if let Some(csv) = self.try_lower_csv_load(name, value) {
                return csv;
            }
            let (expr, inferred) = self.lower_expr(value);
            let expr = checked_record(expr, &guards, ranges, line);
            let (expr, ty) = self.bind_named(name, ann, value, line, expr, inferred, mutable);
            return PirStmt::Let {
                input: self.generated_input(value, ann),
                array: ann
                    .and_then(|ty| crate::array::PirArray::lower(ty, mutable, line, self.space)),
                name: name.clone(),
                ty,
                value: expr,
            };
        }
        let (expr, inferred) = self.lower_expr(value);
        let mut expr = checked_record(expr, &guards, ranges, line);
        let has_check = ann.is_some_and(|t| self.has_check(t));
        if let Some(annotation) = ann.filter(|_| has_check)
            && !self.expr_already_validated(value, annotation)
        {
            expr = self.check_type_expr(expr, annotation, false, line);
        }
        let guard = match ann {
            _ if has_check => None,
            Some(t) => Guard::compile(t, |name| self.declarations.get(name).copied()),
            None => self.inferred_guard(value),
        };
        let ty = ann.map_or(inferred, type_expr_to_ty);
        let mut names = Vec::new();
        collect_pattern_names(pat, &mut names);
        for n in &names {
            self.vars.insert(n.clone(), Ty::Unknown);
        }
        if let Some(plan) = guard {
            plan.bind(pat, &mut |name, part| self.vars.set_guard(name, part));
            if ann.is_some() {
                expr = checked_contract(expr, plan, false, line);
            }
        }
        let lowered_pat = self.lower_pattern(pat);
        PirStmt::LetPattern {
            names,
            pattern: lowered_pat,
            ty,
            value: expr,
        }
    }

    pub(super) fn lower_pattern(&mut self, pat: &Pattern) -> PirPattern {
        match pat {
            Pattern::Ident(n) => PirPattern::Ident(n.clone()),
            Pattern::List(items) => PirPattern::List(
                items
                    .iter()
                    .map(|it| match it {
                        ListPatItem::Rest(n) => PirListPatItem::Rest(n.clone()),
                        ListPatItem::Item { pat, default } => PirListPatItem::Item {
                            pat: self.lower_pattern(pat),
                            default: default.as_ref().map(|d| self.lower_expr(d).0),
                        },
                    })
                    .collect(),
            ),
            Pattern::Record(fields) => PirPattern::Record(
                fields
                    .iter()
                    .map(|f| match f {
                        RecPatField::Rest(n) => PirRecPatField::Rest(n.clone()),
                        RecPatField::Field { name, pat, default } => PirRecPatField::Field {
                            name: name.clone(),
                            pat: self.lower_pattern(pat),
                            default: default.as_ref().map(|d| self.lower_expr(d).0),
                        },
                    })
                    .collect(),
            ),
        }
    }

    fn lower_if(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&ElseBranch>,
    ) -> PirStmt {
        let (cond_e, _) = self.lower_expr(cond);
        let saved = self.vars.clone();
        if let Expr::Is {
            target: IsTarget::Named { bindings, .. },
            ..
        } = cond
        {
            let mut names = Vec::new();
            for pat in bindings {
                collect_pattern_names(pat, &mut names);
            }
            for n in names {
                self.vars.insert(n, Ty::Unknown);
            }
        }
        let then_body = self.lower_block(then_block);
        self.vars = saved;
        let else_body = match else_branch {
            Some(ElseBranch::Block(b)) => self.lower_block(b),
            Some(ElseBranch::ElseIf(inner)) => vec![self.lower_stmt(inner)],
            None => Vec::new(),
        };
        PirStmt::If {
            cond: cond_e,
            then_body,
            else_body,
        }
    }

    fn try_lower_csv_load(&mut self, var_name: &str, expr: &Expr) -> Option<PirStmt> {
        let Expr::Or { left, action, .. } = expr else {
            return None;
        };
        let Expr::As {
            expr: read_expr,
            ty: TypeExpr::List(elem_ty),
            ..
        } = left.as_ref()
        else {
            return None;
        };
        let TypeExpr::Named { path: ty_path, .. } = elem_ty.as_ref() else {
            return None;
        };
        let Expr::Call { callee, args, .. } = read_expr.as_ref() else {
            return None;
        };
        if !matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "read") {
            return None;
        }
        let path = args.first().and_then(|(_, e)| extract_plain_str(e))?;
        if std::path::Path::new(&path)
            .extension()
            .and_then(|ext| ext.to_str())
            != Some("csv")
        {
            return None;
        }
        let record_name = ty_path.last()?.clone();
        let exit_msg = match action {
            OrAction::Exit(Some(e)) => extract_plain_str(e)?,
            _ => return None,
        };
        self.vars.insert(
            var_name.to_owned(),
            Ty::List(Box::new(Ty::Record(record_name.clone()))),
        );
        Some(PirStmt::LoadCsv {
            var_name: var_name.to_owned(),
            record_name,
            path,
            exit_msg,
        })
    }

    fn lower_expr_stmt(&mut self, expr: &Expr, line: usize) -> PirStmt {
        match expr {
            Expr::Call { callee, args, .. } => {
                if let Expr::Ident { name, .. } = callee.as_ref() {
                    if name == "print" && !args.iter().any(|(spread, _)| *spread) {
                        return PirStmt::Print(self.lower_print_args(args));
                    }
                    if name == "assert" {
                        let cond = args
                            .first()
                            .map_or(PirExpr::Bool(false), |(_, e)| self.lower_expr(e).0);
                        let message = args.get(1).map_or_else(
                            || PirExpr::Text("the condition is false".into()),
                            |(_, e)| self.lower_expr(e).0,
                        );
                        return PirStmt::Assert {
                            cond,
                            message,
                            line,
                        };
                    }
                }
                if let Expr::Field { value, field, .. } = callee.as_ref()
                    && let Expr::Ident { name, .. } = value.as_ref()
                    && name == "mem"
                    && field == "limit"
                {
                    return self.lower_mem_limit(expr, args);
                }
                PirStmt::Expr(self.lower_expr(expr).0)
            }
            Expr::For { kind, body, .. } => self.lower_for(kind, body),
            _ => PirStmt::Expr(self.lower_expr(expr).0),
        }
    }

    fn lower_print_args(&mut self, args: &[(bool, Expr)]) -> Vec<PirPrintPart> {
        let mut parts = Vec::new();
        for (idx, (_, e)) in args.iter().enumerate() {
            if idx > 0 {
                parts.push(PirPrintPart::Lit(" ".to_owned()));
            }
            parts.extend(self.lower_print_arg(e));
        }
        parts
    }

    fn lower_mem_limit(&mut self, call: &Expr, args: &[(bool, Expr)]) -> PirStmt {
        let limit_bytes = match args.first() {
            Some((_, Expr::Int { value, unit, .. })) => {
                let base = u64::try_from(*value).unwrap_or(prpl_constants::memory::DEFAULT_BUDGET);
                let mult = unit
                    .as_deref()
                    .and_then(prpl_stdlib_meta::parse_mem_unit_multiplier)
                    .unwrap_or(1);
                base.saturating_mul(mult)
            }
            Some((_, Expr::Str { parts, .. })) => {
                if let [StrPart::Literal(s)] = parts.as_slice() {
                    prpl_stdlib_meta::parse_mem_size_str(s)
                        .unwrap_or(prpl_constants::memory::DEFAULT_BUDGET)
                } else {
                    return PirStmt::Expr(self.lower_expr(call).0);
                }
            }
            _ => return PirStmt::Expr(self.lower_expr(call).0),
        };
        let body = match args.get(1) {
            Some((
                _,
                Expr::Lambda {
                    body: LambdaBody::Block(b),
                    ..
                },
            )) => self.lower_function_block(b, None, None, None),
            Some((
                _,
                Expr::Lambda {
                    body: LambdaBody::Expr(e),
                    ..
                },
            )) => vec![PirStmt::Expr(self.lower_expr(e).0)],
            Some((_, other)) => vec![PirStmt::Expr(self.lower_expr(other).0)],
            None => Vec::new(),
        };
        PirStmt::MemLimit { limit_bytes, body }
    }

    pub(super) fn lower_for(&mut self, kind: &ForKind, body: &Block) -> PirStmt {
        match kind {
            ForKind::While(cond) => PirStmt::While {
                cond: self.lower_expr(cond).0,
                body: self.lower_block(body),
            },
            ForKind::Forever => PirStmt::Forever {
                body: self.lower_block(body),
            },
            ForKind::Each { pat, iter, cap } => self.lower_for_each(pat, iter, cap.as_ref(), body),
        }
    }

    fn lower_for_range(
        &mut self,
        var: &str,
        start: &Expr,
        end: &Expr,
        inclusive: bool,
        cap_opt: Option<usize>,
        body: &Block,
    ) -> PirStmt {
        let (s, _) = self.lower_expr(start);
        let (e, _) = self.lower_expr(end);
        let saved = self.vars.clone();
        self.vars.insert(var.to_owned(), Ty::Int);
        let b = self.lower_block(body);
        self.vars = saved;
        if let Some(cap_n) = cap_opt {
            return PirStmt::CapFor {
                var: var.to_owned(),
                start: s,
                end: e,
                inclusive,
                cap: cap_n,
                body: b,
            };
        }
        PirStmt::ForRange {
            var: var.to_owned(),
            start: s,
            end: e,
            inclusive,
            body: b,
        }
    }

    fn lower_for_each(
        &mut self,
        pat: &Pattern,
        iter: &Expr,
        cap: Option<&CapSpec>,
        body: &Block,
    ) -> PirStmt {
        let cap_opt = cap.map(|c| match c {
            CapSpec::Fixed(v) => usize::try_from(*v).unwrap_or(0),
            CapSpec::Auto => 0,
        });
        if let Pattern::Ident(var) = pat {
            if let Expr::Range {
                start,
                end,
                inclusive,
                ..
            } = iter
            {
                return self.lower_for_range(var, start, end, *inclusive, cap_opt, body);
            }
            if cap_opt.is_none()
                && let Expr::Ident { name: list_var, .. } = iter
                && let Some(Ty::List(elem)) = self.vars.get(list_var).cloned()
                && let Ty::Record(record_name) = *elem
                && self.checked.records.contains_key(&record_name)
            {
                let saved = self.vars.clone();
                self.vars
                    .insert(var.clone(), Ty::Record(record_name.clone()));
                if let Some(item) = self.inferred_guard(iter).and_then(|g| g.iteration_item()) {
                    self.vars.set_guard(var, item);
                }
                let b = self.lower_block(body);
                self.vars = saved;
                return PirStmt::ForRecordList {
                    var: var.clone(),
                    record_name,
                    list_var: list_var.clone(),
                    body: b,
                };
            }
        }
        let (iter_e, iter_ty) = self.lower_expr(iter);
        let item = self.inferred_guard(iter).and_then(|g| g.iteration_item());
        let elem_ty = match iter_ty {
            Ty::List(elem) => *elem,
            Ty::Text => Ty::Text,
            _ => Ty::Unknown,
        };
        let mut pat_names = Vec::new();
        collect_pattern_names(pat, &mut pat_names);
        let saved = self.vars.clone();
        for name in &pat_names {
            self.vars.insert(name.clone(), elem_ty.clone());
        }
        if let Some(plan) = item {
            plan.bind(pat, &mut |name, part| self.vars.set_guard(name, part));
        }
        let b = self.lower_block(body);
        self.vars = saved;
        PirStmt::ForEach {
            pat_names,
            iter: iter_e,
            cap: cap_opt,
            body: b,
        }
    }

    fn lower_print_arg(&mut self, expr: &Expr) -> Vec<PirPrintPart> {
        if let Expr::Str { parts, .. } = expr {
            return parts
                .iter()
                .map(|p| match p {
                    StrPart::Literal(s) => PirPrintPart::Lit(s.clone()),
                    StrPart::Interp(inner) => {
                        let (e, ty) = self.lower_expr(inner);
                        PirPrintPart::Expr(e, ty)
                    }
                })
                .collect();
        }
        let (e, ty) = self.lower_expr(expr);
        vec![PirPrintPart::Expr(e, ty)]
    }
}

fn binding_scalar_limits<'a>(
    declarations: &std::collections::BTreeMap<&'a str, &'a prpl_syntax::ast::TypeDecl>,
    ann: Option<&'a TypeExpr>,
    has_check: bool,
) -> Option<&'a TypeExpr> {
    if has_check {
        return None;
    }
    ann.and_then(|ty| {
        prpl_syntax::aliases::binding_limits(ty, |name| declarations.get(name).copied())
    })
    .filter(|t| prpl_syntax::aliases::is_scalar_range(t))
}

pub(super) fn scalar_limits(annotation: &TypeExpr) -> Option<(crate::PirLimits, Scalar)> {
    Some((
        extract_type_limits(annotation)?,
        Scalar::from_limits(annotation)?,
    ))
}

pub(super) fn checked_range(
    expr: PirExpr,
    (lo, hi, message): crate::PirLimits,
    scalar: Scalar,
    line: usize,
) -> PirExpr {
    PirExpr::CheckRange {
        scalar,
        expr: Box::new(expr),
        lo,
        hi,
        message,
        line,
    }
}

fn word_binding(
    format: prpl_syntax::bitwise::IntFormat,
    value: &Expr,
    expr: PirExpr,
    line: usize,
) -> PirExpr {
    let operation =
        if let Some((limbs, negative, _)) = prpl_syntax::bitwise::IntFormat::wide_literal(value) {
            crate::PirWord::Wide(limbs, negative)
        } else if let Some(n) = format.magnitude(value) {
            crate::PirWord::Magnitude(n)
        } else {
            crate::PirWord::Bind(Box::new(expr))
        };
    PirExpr::Word {
        format,
        operation,
        line,
    }
}

fn checked_assignment(name: &str, expr: PirExpr, guard: &Guard, line: usize) -> PirExpr {
    // When the receiver is exactly this binding, its prefix is already valid
    // and the method lowering checks the new item. Other receivers may have
    // been annotated with a wider element type.
    if let PirExpr::MethodCall {
        receiver,
        method,
        args,
        ..
    } = &expr
        && method == "push"
        && matches!(receiver.as_ref(), PirExpr::Var(base,_) if base==name)
        && matches!(args.as_slice(), [PirExpr::CheckContract { .. }])
    {
        return expr;
    }
    if matches!(&expr, PirExpr::CheckContract {guard:g,fallible:false,..} if guard==g) {
        return expr;
    }
    checked_contract(expr, guard.clone(), false, line)
}

/// Check only the appended item when the prefix already satisfies this plan.
/// A bound on the length of the list itself needs a check of the new list.
pub(super) fn checked_method(mut expr: PirExpr, guard: &Guard, line: usize) -> PirExpr {
    if let PirExpr::MethodCall { method, args, .. } = &mut expr
        && method == "push"
        && let [item] = args.as_mut_slice()
        && !matches!(item, PirExpr::Spread(_))
        && let Some(child) = guard.item()
    {
        let value = std::mem::replace(item, PirExpr::Null);
        *item = checked_contract(value, child, false, line);
        return expr;
    }
    checked_contract(expr, guard.clone(), false, line)
}

pub(super) fn checked_contract(
    expr: PirExpr,
    guard: Guard,
    fallible: bool,
    line: usize,
) -> PirExpr {
    PirExpr::CheckContract {
        expr: Box::new(expr),
        guard,
        fallible,
        line,
    }
}

fn checked_record(
    mut expr: PirExpr,
    guards: &prpl_syntax::record_ranges::FieldGuards,
    ranges: Vec<prpl_syntax::record_ranges::MergedRange>,
    line: usize,
) -> PirExpr {
    if ranges.is_empty() {
        guard_record_fields(&mut expr, guards, line);
        expr
    } else {
        PirExpr::CheckRecord {
            expr: Box::new(expr),
            ranges,
            line,
        }
    }
}

fn guard_record_fields(
    expr: &mut PirExpr,
    guards: &prpl_syntax::record_ranges::FieldGuards,
    line: usize,
) {
    use prpl_syntax::record_ranges::FieldCheck;
    let PirExpr::RecordLit { fields, .. } = expr else {
        return;
    };
    for (index, guard) in guards {
        let crate::PirRecordField::Field { value, .. } = &mut fields[*index] else {
            continue;
        };
        match &guard.check {
            FieldCheck::Record(children) => guard_record_fields(value, children, line),
            FieldCheck::Integer(limits) => {
                if let Some(bounds) = extract_type_limits(limits) {
                    let expr = std::mem::replace(value, PirExpr::Null);
                    *value = checked_range(expr, bounds, Scalar::Int, line);
                }
            }
        }
    }
}
