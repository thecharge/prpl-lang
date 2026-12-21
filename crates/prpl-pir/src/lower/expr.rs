//! Expression lowering for [`LowerCtx`].

use super::{
    LowerCtx, collect_pattern_names, extract_type_args, extract_type_limits, pattern_primary_name,
    scale_int_unit, type_expr_name, type_expr_to_ty,
};
use crate::{
    PirExpr, PirIndexItem, PirIsTarget, PirOrAction, PirPrintPart, PirRecordField, PirStmt,
};
use prpl_check::Ty;
use prpl_syntax::ast::{
    BinOp, Expr, IndexItem, IsTarget, LambdaBody, OrAction, Pattern, RecordFieldInit, StrPart,
    TypeExpr, UnaryOp,
};
use prpl_syntax::primary::Primary;

impl LowerCtx<'_> {
    pub(super) fn lower_expr(&mut self, expr: &Expr) -> (PirExpr, Ty) {
        match expr {
            Expr::Unary { op, expr, .. } => self.lower_unary(*op, expr),
            Expr::Binary {
                op, left, right, ..
            } => self.lower_binary(*op, left, right),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => self.lower_ternary(cond, then_expr, else_expr),
            Expr::Range {
                start,
                end,
                inclusive,
                ..
            } => {
                let (s, _) = self.lower_expr(start);
                let (e, _) = self.lower_expr(end);
                (
                    PirExpr::Range {
                        start: Box::new(s),
                        end: Box::new(e),
                        inclusive: *inclusive,
                    },
                    Ty::List(Box::new(Ty::Int)),
                )
            }
            Expr::As { expr, ty, .. } => self.lower_as_expr(expr, ty),
            Expr::Is { expr, target, .. } => self.lower_is(expr, target),
            Expr::Or { left, action, line } => self.lower_or(left, action, *line),
            Expr::Pipe { left, right, .. } => self.lower_pipe(left, right),
            Expr::Call { callee, args, .. } => self.lower_call(callee, args),
            Expr::Field { value, field, .. } => self.lower_field(value, field),
            Expr::Index { value, indices, .. } => self.lower_index(value, indices),
            Expr::Lambda { params, body, .. } => self.lower_lambda(params, body),
            Expr::For { kind, body, .. } => {
                let stmt = self.lower_for(kind, body);
                let item = yielded_type(&stmt);
                (PirExpr::ForExpr(Box::new(stmt)), Ty::List(Box::new(item)))
            }
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Str { .. }
            | Expr::Ident { .. }
            | Expr::List { .. }
            | Expr::Record { .. } => {
                let value = expr.primary().expect("primary expression");
                self.lower_primary(value)
            }
        }
    }

    fn lower_unary(&mut self, op: UnaryOp, expr: &Expr) -> (PirExpr, Ty) {
        let (inner, ty) = self.lower_expr(expr);
        let out_ty = match op {
            UnaryOp::Not => Ty::Bool,
            UnaryOp::Neg => ty,
        };
        (
            PirExpr::Unary {
                op,
                expr: Box::new(inner),
            },
            out_ty,
        )
    }

    fn lower_ternary(&mut self, cond: &Expr, then_expr: &Expr, else_expr: &Expr) -> (PirExpr, Ty) {
        let (c, _) = self.lower_expr(cond);
        let (t, tty) = self.lower_expr(then_expr);
        let (e, ety) = self.lower_expr(else_expr);
        let ty = if tty == ety { tty } else { Ty::Unknown };
        (
            PirExpr::Ternary {
                cond: Box::new(c),
                then_expr: Box::new(t),
                else_expr: Box::new(e),
                ty: ty.clone(),
            },
            ty,
        )
    }

    fn lower_primary(&mut self, value: Primary<'_>) -> (PirExpr, Ty) {
        match value {
            Primary::Int(value, unit) => (PirExpr::Int(scale_int_unit(value, unit)), Ty::Int),
            Primary::Float(value, unit) => {
                if let Some(u) = unit {
                    (
                        PirExpr::Quantity {
                            value,
                            unit: u.to_owned(),
                        },
                        Ty::Float,
                    )
                } else {
                    (PirExpr::Float(value), Ty::Float)
                }
            }
            Primary::Decimal(raw) => (PirExpr::Decimal(raw.to_owned()), Ty::Decimal),
            Primary::Bool(value) => (PirExpr::Bool(value), Ty::Bool),
            Primary::Null => (PirExpr::Null, Ty::Unknown),
            Primary::Text(parts, _) => self.lower_str(parts),
            Primary::Name(name, _) => {
                let ty = self.vars.get(name).cloned().unwrap_or(Ty::Int);
                (PirExpr::Var(name.to_owned(), ty.clone()), ty)
            }
            Primary::List(items, _) => self.lower_list(items),
            Primary::Record(fields, _) => self.lower_record(fields),
        }
    }

    fn lower_as_expr(&mut self, expr: &Expr, ty: &TypeExpr) -> (PirExpr, Ty) {
        let (inner, _) = self.lower_expr(expr);
        let target_ty = type_expr_to_ty(ty);
        (
            PirExpr::As {
                expr: Box::new(inner),
                target_ty: target_ty.clone(),
                target_name: type_expr_name(ty),
                type_args: extract_type_args(ty),
                limits: extract_type_limits(ty),
            },
            target_ty,
        )
    }

    fn lower_str(&mut self, parts: &[StrPart]) -> (PirExpr, Ty) {
        let has_interp = parts.iter().any(|p| matches!(p, StrPart::Interp(_)));
        if !has_interp {
            let mut s = String::new();
            for p in parts {
                if let StrPart::Literal(lit) = p {
                    s.push_str(lit);
                }
            }
            return (PirExpr::Text(s), Ty::Text);
        }
        let lowered = parts
            .iter()
            .map(|p| match p {
                StrPart::Literal(lit) => PirPrintPart::Lit(lit.clone()),
                StrPart::Interp(inner) => {
                    let (e, ty) = self.lower_expr(inner);
                    PirPrintPart::Expr(e, ty)
                }
            })
            .collect();
        (PirExpr::Format(lowered), Ty::Text)
    }

    fn lower_list(&mut self, items: &[(bool, Expr)]) -> (PirExpr, Ty) {
        let mut elem_ty = Ty::Unknown;
        let mut lowered = Vec::with_capacity(items.len());
        for (spread, item) in items {
            let (e, ty) = self.lower_expr(item);
            if elem_ty == Ty::Unknown {
                elem_ty = if *spread {
                    match ty {
                        Ty::List(inner) => *inner,
                        other => other,
                    }
                } else {
                    ty
                };
            }
            lowered.push((*spread, e));
        }
        (
            PirExpr::List {
                items: lowered,
                elem_ty: elem_ty.clone(),
            },
            Ty::List(Box::new(elem_ty)),
        )
    }

    fn lower_record(&mut self, fields: &[RecordFieldInit]) -> (PirExpr, Ty) {
        let lowered = fields
            .iter()
            .map(|f| match f {
                RecordFieldInit::Spread(e) => PirRecordField::Spread(self.lower_expr(e).0),
                RecordFieldInit::Field { name, value } => PirRecordField::Field {
                    name: name.clone(),
                    value: self.lower_expr(value).0,
                },
            })
            .collect();
        (
            PirExpr::RecordLit {
                fields: lowered,
                ty: Ty::Unknown,
            },
            Ty::Unknown,
        )
    }

    fn lower_is(&mut self, expr: &Expr, target: &IsTarget) -> (PirExpr, Ty) {
        let (inner, _) = self.lower_expr(expr);
        let pir_target = match target {
            IsTarget::Null => PirIsTarget::Null,
            IsTarget::Named { path, bindings } => {
                let mut names = Vec::new();
                for pat in bindings {
                    match pat {
                        Pattern::Ident(n) => names.push(n.clone()),
                        other => collect_pattern_names(other, &mut names),
                    }
                }
                PirIsTarget::Named {
                    path: path.clone(),
                    bindings: names,
                }
            }
        };
        (
            PirExpr::Is {
                expr: Box::new(inner),
                target: pir_target,
            },
            Ty::Bool,
        )
    }

    fn lower_or(&mut self, left: &Expr, action: &OrAction, line: usize) -> (PirExpr, Ty) {
        let (lv, lty) = self.lower_expr(left);
        let (fallback, pir_action) = match action {
            OrAction::Default(e) => (self.lower_expr(e).0, PirOrAction::Default),
            OrAction::Return(opt) => (
                PirExpr::Null,
                PirOrAction::Return(
                    opt.as_ref()
                        .map(|e| Box::new(self.lower_return_value(e, line))),
                ),
            ),
            OrAction::Exit(opt) => (
                PirExpr::Null,
                PirOrAction::Exit(opt.as_ref().map(|e| Box::new(self.lower_expr(e).0))),
            ),
            OrAction::Skip => (PirExpr::Null, PirOrAction::Skip),
            OrAction::Stop => (PirExpr::Null, PirOrAction::Stop),
        };
        let out_ty = match lty {
            Ty::Result(inner) => *inner,
            other => other,
        };
        (
            PirExpr::OrElse {
                left: Box::new(lv),
                fallback: Box::new(fallback),
                action: pir_action,
                ty: out_ty.clone(),
            },
            out_ty,
        )
    }

    fn lower_pipe(&mut self, left: &Expr, right: &Expr) -> (PirExpr, Ty) {
        let (lhs, _) = self.lower_expr(left);
        match right {
            Expr::Call { callee, args, .. } => {
                let mut all_args = Vec::with_capacity(args.len() + 1);
                all_args.push(lhs);
                for (_, a) in args {
                    all_args.push(self.lower_expr(a).0);
                }
                self.build_call_with_lowered_args(callee, all_args)
            }
            _ => self.build_call_with_lowered_args(right, vec![lhs]),
        }
    }

    fn lower_field(&mut self, value: &Expr, field: &str) -> (PirExpr, Ty) {
        if let Expr::Ident { name: base, .. } = value
            && let Some(Ty::Record(rec_name)) = self.vars.get(base).cloned()
            && let Some(schema) = self.checked.records.get(&rec_name)
            && let Some(f) = schema.fields.iter().find(|f| f.name == field)
        {
            return (
                PirExpr::Field {
                    base: base.clone(),
                    record_name: rec_name,
                    field: field.to_owned(),
                    ty: f.ty.clone(),
                },
                f.ty.clone(),
            );
        }
        let (base_e, _) = self.lower_expr(value);
        (
            PirExpr::FieldExpr {
                base: Box::new(base_e),
                field: field.to_owned(),
                ty: Ty::Unknown,
            },
            Ty::Unknown,
        )
    }

    fn lower_index(&mut self, value: &Expr, indices: &[IndexItem]) -> (PirExpr, Ty) {
        let (base, bty) = self.lower_expr(value);
        let elem_ty = match &bty {
            Ty::List(e) => (**e).clone(),
            _ => Ty::Int,
        };
        if indices.len() == 1
            && let IndexItem::Single(e) = &indices[0]
        {
            let idx_expr = self.lower_expr(e).0;
            return (
                PirExpr::Index {
                    base: Box::new(base),
                    index: Box::new(idx_expr),
                    ty: elem_ty.clone(),
                },
                elem_ty,
            );
        }
        let items = indices
            .iter()
            .map(|item| match item {
                IndexItem::Single(e) => PirIndexItem::Single(self.lower_expr(e).0),
                IndexItem::Slice {
                    start,
                    end,
                    step,
                    inclusive,
                } => PirIndexItem::Slice {
                    start: start.as_ref().map(|e| Box::new(self.lower_expr(e).0)),
                    end: end.as_ref().map(|e| Box::new(self.lower_expr(e).0)),
                    step: step.as_ref().map(|e| Box::new(self.lower_expr(e).0)),
                    inclusive: *inclusive,
                },
            })
            .collect();
        (
            PirExpr::Slice {
                base: Box::new(base),
                items,
                ty: bty.clone(),
            },
            bty,
        )
    }

    fn lower_lambda(
        &mut self,
        params: &[(Pattern, Option<TypeExpr>)],
        body: &LambdaBody,
    ) -> (PirExpr, Ty) {
        let saved = self.vars.clone();
        let mut lowered_params = Vec::with_capacity(params.len());
        for (idx, (pat, ty_opt)) in params.iter().enumerate() {
            let ty = ty_opt.as_ref().map_or(Ty::Unknown, type_expr_to_ty);
            let name = pattern_primary_name(pat).unwrap_or_else(|| format!("__p{idx}"));
            let mut all = Vec::new();
            collect_pattern_names(pat, &mut all);
            for n in all {
                self.vars.insert(n, ty.clone());
            }
            lowered_params.push((name, ty));
        }
        let (pir_body, ret_ty) = match body {
            LambdaBody::Expr(e) => {
                let (le, lt) = self.lower_expr(e);
                (vec![PirStmt::Return(Some(le))], lt)
            }
            LambdaBody::Block(b) => (self.lower_function_block(b, None), Ty::Unknown),
        };
        self.vars = saved;
        (
            PirExpr::Lambda {
                params: lowered_params,
                body: pir_body,
                ret_ty: ret_ty.clone(),
            },
            ret_ty,
        )
    }

    fn lower_binary(&mut self, op: BinOp, left: &Expr, right: &Expr) -> (PirExpr, Ty) {
        let (l, lt) = self.lower_expr(left);
        let (r, _) = self.lower_expr(right);
        let ty = match op {
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or => Ty::Bool,
            _ => lt,
        };
        (
            PirExpr::Binary {
                op,
                left: Box::new(l),
                right: Box::new(r),
                ty: ty.clone(),
            },
            ty,
        )
    }

    fn lower_call(&mut self, callee: &Expr, args: &[(bool, Expr)]) -> (PirExpr, Ty) {
        if let Expr::Ident { name, .. } = callee
            && name == "len"
            && !self.checked.functions.contains_key(name)
            && !self.vars.contains_key(name)
            && let [(false, Expr::Ident { name: list_var, .. })] = args
            && matches!(self.vars.get(list_var), Some(Ty::List(_)))
        {
            return (PirExpr::ListLen(list_var.clone()), Ty::Int);
        }
        let lowered_args: Vec<PirExpr> = args
            .iter()
            .map(|(spread, a)| {
                let e = self.lower_expr(a).0;
                if *spread {
                    PirExpr::Spread(Box::new(e))
                } else {
                    e
                }
            })
            .collect();
        self.build_call_with_lowered_args(callee, lowered_args)
    }

    fn build_call_with_lowered_args(&mut self, callee: &Expr, args: Vec<PirExpr>) -> (PirExpr, Ty) {
        match callee {
            Expr::Ident { name, line, .. } => {
                let ret_ty = self.infer_call_ret_ty(name);
                (
                    PirExpr::Call {
                        line: *line,
                        callee: name.clone(),
                        args,
                        ret_ty: ret_ty.clone(),
                    },
                    ret_ty,
                )
            }
            Expr::Field { value, field, .. } => {
                let (recv, _) = self.lower_expr(value);
                let ret_ty = infer_method_ret_ty(value, field);
                (
                    PirExpr::MethodCall {
                        receiver: Box::new(recv),
                        method: field.clone(),
                        args,
                        ret_ty: ret_ty.clone(),
                    },
                    ret_ty,
                )
            }
            other => {
                let (ce, _) = self.lower_expr(other);
                (
                    PirExpr::IndirectCall {
                        callee: Box::new(ce),
                        args,
                        ret_ty: Ty::Unknown,
                    },
                    Ty::Unknown,
                )
            }
        }
    }

    fn infer_call_ret_ty(&self, name: &str) -> Ty {
        if let Some(sig) = self.checked.functions.get(name) {
            return sig.ret.clone();
        }
        match name {
            "print" | "assert" | "sleep" | "write" | "write_csv" => Ty::Void,
            "float" | "sqrt" | "pow" => Ty::Float,
            "text" | "env" => Ty::Text,
            "read" => Ty::Data,
            "read_lines" | "read_chunks" => Ty::List(Box::new(Ty::Text)),
            "fill" => Ty::List(Box::new(Ty::Int)),
            _ => Ty::Int,
        }
    }
}

fn infer_method_ret_ty(receiver: &Expr, method: &str) -> Ty {
    if let Expr::Ident { name, .. } = receiver {
        match (name.as_str(), method) {
            ("http" | "db" | "fs", _) | ("json" | "csv" | "data", "parse" | "read") => {
                return Ty::Data;
            }
            ("data", "format")
            | ("text" | "json" | "csv", "stringify" | "write" | "join" | "trim") => {
                return Ty::Text;
            }
            ("math" | "stats", _) => return Ty::Float,
            ("bits", _)
            | ("mem", "used" | "peak" | "rss_bytes")
            | ("text", "byte_at" | "byte_len") => return Ty::Int,
            _ => {}
        }
    }
    Ty::Unknown
}

// Preserve a single yield's resolved type across chained list comprehensions.
fn yielded_type(stmt: &PirStmt) -> Ty {
    let (PirStmt::ForEach { body, .. }
    | PirStmt::CapFor { body, .. }
    | PirStmt::ForRange { body, .. }) = stmt
    else {
        return Ty::Unknown;
    };
    let [PirStmt::Yield(value)] = body.as_slice() else {
        return Ty::Unknown;
    };
    match value {
        PirExpr::Call { ret_ty: ty, .. }
        | PirExpr::Var(_, ty)
        | PirExpr::Binary { ty, .. }
        | PirExpr::Field { ty, .. }
        | PirExpr::FieldExpr { ty, .. } => ty.clone(),
        PirExpr::Int(_) => Ty::Int,
        PirExpr::Float(_) => Ty::Float,
        PirExpr::Decimal(_) => Ty::Decimal,
        PirExpr::Bool(_) => Ty::Bool,
        _ => Ty::Unknown,
    }
}
