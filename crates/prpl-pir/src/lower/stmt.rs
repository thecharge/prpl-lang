//! Statement, pattern, loop, and `mem.limit` lowering for [`LowerCtx`].

use super::{
    LowerCtx, collect_pattern_names, extract_plain_str, extract_type_limits, type_expr_to_ty,
};
use crate::{PirExpr, PirListPatItem, PirPattern, PirPrintPart, PirRecPatField, PirStmt};
use prpl_check::Ty;
use prpl_syntax::ast::{
    AssignOp, BinOp, Block, CapSpec, ElseBranch, Expr, ForKind, IsTarget, LambdaBody, ListPatItem,
    OrAction, Pattern, RecPatField, Stmt, StrPart, TypeExpr,
};

impl LowerCtx<'_> {
    pub(super) fn lower_block(&mut self, block: &Block) -> Vec<PirStmt> {
        let outer = self.vars.clone();
        let stmts = block.stmts.iter().map(|s| self.lower_stmt(s)).collect();
        self.vars = outer;
        stmts
    }

    pub(super) fn lower_function_block(
        &mut self,
        block: &Block,
        limits: Option<crate::PirLimits>,
    ) -> Vec<PirStmt> {
        let outer = std::mem::replace(&mut self.return_limits, limits);
        let body = self.lower_block(block);
        self.return_limits = outer;
        body
    }

    pub(super) fn lower_return_value(&mut self, value: &Expr, line: usize) -> PirExpr {
        let expr = self.lower_expr(value).0;
        match self.return_limits.clone() {
            Some(limits) => checked_range(expr, limits, line),
            None => expr,
        }
    }

    pub(super) fn lower_stmt(&mut self, stmt: &Stmt) -> PirStmt {
        match stmt {
            Stmt::Let {
                pat,
                ty,
                value,
                line,
                ..
            } => self.lower_let(pat, ty.as_ref(), value, *line),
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
            Stmt::Yield { value, .. } => PirStmt::Yield(self.lower_expr(value).0),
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
            return PirStmt::AssignTarget {
                target: self.lower_expr(target).0,
                op,
                value: rhs,
            };
        };
        let Some(limits) = self.vars.limits(name).and_then(extract_type_limits) else {
            return PirStmt::Assign {
                name: name.clone(),
                op,
                value: rhs,
            };
        };
        let result = if let Some(bin) = op.binary() {
            let (left, ty) = self.lower_expr(target);
            PirExpr::Binary {
                op: bin,
                left: Box::new(left),
                right: Box::new(rhs),
                ty,
            }
        } else {
            rhs
        };
        PirStmt::Assign {
            name: name.clone(),
            op: AssignOp::Set,
            value: checked_range(result, limits, line),
        }
    }

    fn lower_let(
        &mut self,
        pat: &Pattern,
        ann: Option<&TypeExpr>,
        value: &Expr,
        line: usize,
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
            let mut expr = checked_record(expr, &guards, ranges, line);
            let limits = ann.and_then(|ty| {
                prpl_syntax::aliases::binding_limits(ty, |name| {
                    self.declarations.get(name).copied()
                })
            });
            let ty = limits.or(ann).map_or(inferred, type_expr_to_ty);
            if let Some(annotation) = limits
                && let Some(bounds) = extract_type_limits(annotation)
            {
                expr = checked_range(expr, bounds, line);
                self.vars
                    .insert_bounded(name.clone(), ty.clone(), annotation);
            } else {
                self.vars.insert(name.clone(), ty.clone());
            }
            return PirStmt::Let {
                name: name.clone(),
                ty,
                value: expr,
            };
        }
        let (expr, inferred) = self.lower_expr(value);
        let expr = checked_record(expr, &guards, ranges, line);
        let ty = ann.map_or(inferred, type_expr_to_ty);
        let mut names = Vec::new();
        collect_pattern_names(pat, &mut names);
        for n in &names {
            self.vars.insert(n.clone(), Ty::Unknown);
        }
        let lowered_pat = self.lower_pattern(pat);
        PirStmt::LetPattern {
            names,
            pattern: lowered_pat,
            ty,
            value: expr,
        }
    }

    fn lower_pattern(&mut self, pat: &Pattern) -> PirPattern {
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
            Some(ElseBranch::Block(b)) => self.lower_function_block(b, None),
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
                    if name == "print" {
                        return PirStmt::Print(self.lower_print_args(args));
                    }
                    if name == "assert" {
                        let cond = args
                            .first()
                            .map_or(PirExpr::Bool(false), |(_, e)| self.lower_expr(e).0);
                        let message = args
                            .get(1)
                            .and_then(|(_, e)| extract_plain_str(e))
                            .unwrap_or_else(|| "the condition is false".into());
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
                    .and_then(prpl_stdlib::parse_mem_unit_multiplier)
                    .unwrap_or(1);
                base.saturating_mul(mult)
            }
            Some((_, Expr::Str { parts, .. })) => {
                if let [StrPart::Literal(s)] = parts.as_slice() {
                    prpl_stdlib::parse_mem_size_str(s)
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
            )) => self.lower_function_block(b, None),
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
        let (raw_e, _) = self.lower_expr(end);
        let e = if inclusive {
            PirExpr::Binary {
                op: BinOp::Add,
                left: Box::new(raw_e),
                right: Box::new(PirExpr::Int(1)),
                ty: Ty::Int,
            }
        } else {
            raw_e
        };
        let saved = self.vars.clone();
        self.vars.insert(var.to_owned(), Ty::Int);
        let b = self.lower_block(body);
        self.vars = saved;
        if let Some(cap_n) = cap_opt {
            return PirStmt::CapFor {
                var: var.to_owned(),
                start: s,
                end: e,
                cap: cap_n,
                body: b,
            };
        }
        PirStmt::ForRange {
            var: var.to_owned(),
            start: s,
            end: e,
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

pub(super) fn checked_range(
    expr: PirExpr,
    (lo, hi, message): crate::PirLimits,
    line: usize,
) -> PirExpr {
    PirExpr::CheckRange {
        expr: Box::new(expr),
        lo,
        hi,
        message,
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
                    *value = checked_range(expr, bounds, line);
                }
            }
        }
    }
}
