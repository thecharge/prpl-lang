//! Statement, pattern, loop, and `mem.limit` lowering for [`LowerCtx`].

use super::{LowerCtx, collect_pattern_names, extract_plain_str, limit_bound_f64, type_expr_to_ty};
use crate::{PirExpr, PirListPatItem, PirPattern, PirPrintPart, PirRecPatField, PirStmt};
use prpl_check::Ty;
use prpl_syntax::ast::{
    BinOp, Block, CapSpec, ElseBranch, Expr, ForKind, IsTarget, LambdaBody, ListPatItem, OrAction,
    Pattern, RecPatField, Stmt, StrPart, TypeExpr,
};

impl LowerCtx<'_> {
    pub(super) fn lower_block(&mut self, block: &Block) -> Vec<PirStmt> {
        block.stmts.iter().map(|s| self.lower_stmt(s)).collect()
    }

    pub(super) fn lower_stmt(&mut self, stmt: &Stmt) -> PirStmt {
        match stmt {
            Stmt::Let { pat, ty, value, .. } => self.lower_let(pat, ty.as_ref(), value),
            Stmt::Assign {
                target, op, value, ..
            } => {
                let (val, _) = self.lower_expr(value);
                if let Expr::Ident { name, .. } = target {
                    PirStmt::Assign {
                        name: name.clone(),
                        op: *op,
                        value: val,
                    }
                } else {
                    let (tgt, _) = self.lower_expr(target);
                    PirStmt::AssignTarget {
                        target: tgt,
                        op: *op,
                        value: val,
                    }
                }
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => self.lower_if(cond, then_block, else_branch.as_ref()),
            Stmt::Return { value, .. } => {
                PirStmt::Return(value.as_ref().map(|e| self.lower_expr(e).0))
            }
            Stmt::Defer { expr, .. } => PirStmt::Defer(self.lower_expr(expr).0),
            Stmt::Yield { value, .. } => PirStmt::Yield(self.lower_expr(value).0),
            Stmt::Skip { .. } => PirStmt::Skip,
            Stmt::Stop { .. } => PirStmt::Stop,
            Stmt::Exit { message, .. } => {
                PirStmt::Exit(message.as_ref().and_then(extract_plain_str))
            }
            Stmt::Expr { expr, line } => self.lower_expr_stmt(expr, *line),
        }
    }

    fn lower_let(&mut self, pat: &Pattern, ann: Option<&TypeExpr>, value: &Expr) -> PirStmt {
        if let Pattern::Ident(name) = pat {
            if let Some(csv) = self.try_lower_csv_load(name, value) {
                return csv;
            }
            let (mut expr, inferred) = self.lower_expr(value);
            if let Some(TypeExpr::Limits { lo, hi, .. }) = ann {
                expr = PirExpr::CheckRange {
                    expr: Box::new(expr),
                    lo: lo.as_ref().and_then(limit_bound_f64),
                    hi: hi.as_ref().and_then(limit_bound_f64),
                    line: 0,
                };
            }
            let ty = ann.map_or(inferred, type_expr_to_ty);
            self.vars.insert(name.clone(), ty.clone());
            return PirStmt::Let {
                name: name.clone(),
                ty,
                value: expr,
            };
        }
        let (expr, inferred) = self.lower_expr(value);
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
            OrAction::Exit(Some(e)) => extract_plain_str(e).unwrap_or_else(|| "load failed".into()),
            _ => "load failed".into(),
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
                    return self.lower_mem_limit(args);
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

    fn lower_mem_limit(&mut self, args: &[(bool, Expr)]) -> PirStmt {
        let limit_bytes = match args.first() {
            Some((_, Expr::Int { value, unit, .. })) => {
                let base = u64::try_from(*value).unwrap_or(65_536);
                let mult = unit
                    .as_deref()
                    .and_then(prpl_stdlib::parse_mem_unit_multiplier)
                    .unwrap_or(1);
                base.saturating_mul(mult)
            }
            Some((_, Expr::Str { parts, .. })) => {
                if let [StrPart::Literal(s)] = parts.as_slice() {
                    prpl_stdlib::parse_mem_size_str(s).unwrap_or(65_536)
                } else {
                    65_536
                }
            }
            _ => 65_536,
        };
        let body = match args.get(1) {
            Some((
                _,
                Expr::Lambda {
                    body: LambdaBody::Block(b),
                    ..
                },
            )) => self.lower_block(b),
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
