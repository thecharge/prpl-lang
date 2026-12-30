//! Expression lowering for [`LowerCtx`].

use super::{
    LowerCtx, collect_pattern_names, extract_type_args, extract_type_limits, scale_int_unit,
    type_expr_to_ty,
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
use prpl_syntax::range_guard::Guard;

impl LowerCtx<'_> {
    pub(super) fn lower_expr(&mut self, expr: &Expr) -> (PirExpr, Ty) {
        match expr {
            Expr::Unary { op, expr, line } => self.lower_unary(*op, expr, *line),
            Expr::Binary {
                op,
                left,
                right,
                line,
            } => self.lower_binary(*op, left, right, *line),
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
                line,
            } => {
                let (s, _) = self.lower_expr(start);
                let (e, _) = self.lower_expr(end);
                (
                    PirExpr::Range {
                        line: *line,
                        start: Box::new(s),
                        end: Box::new(e),
                        inclusive: *inclusive,
                    },
                    Ty::List(Box::new(Ty::Int)),
                )
            }
            Expr::As { expr, ty, line } => self.lower_as_expr(expr, ty, *line),
            Expr::Is { expr, target, .. } => self.lower_is(expr, target),
            Expr::Or {
                left, action, line, ..
            } => self.lower_or(left, action, *line),
            Expr::Pipe { left, right, .. } => self.lower_pipe(left, right),
            Expr::Call { callee, args, .. } => self.lower_call(callee, args),
            Expr::Field {
                value, field, line, ..
            } => self.lower_field(value, field, *line),
            Expr::Index {
                value,
                indices,
                line,
            } => self.lower_index(value, indices, *line),
            Expr::Lambda { params, body, line } => self.lower_lambda(params, body, *line, None),
            Expr::For { kind, body, line } => {
                let outer = self.yield_guard.take();
                let stmt = self.lower_for(kind, body);
                self.yield_guard = outer;
                let item = yielded_type(&stmt);
                (
                    PirExpr::ForExpr(Box::new(stmt), *line),
                    Ty::List(Box::new(item)),
                )
            }
            Expr::Int { .. }
            | Expr::WideInt { .. }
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

    fn lower_unary(&mut self, op: UnaryOp, expr: &Expr, line: usize) -> (PirExpr, Ty) {
        if op == UnaryOp::Neg
            && let Expr::WideInt {
                limbs, unit: None, ..
            } = expr
        {
            return (
                PirExpr::Word {
                    format: prpl_syntax::bitwise::IntFormat {
                        width: prpl_syntax::bitwise::Width::Hex,
                        signed: true,
                    },
                    operation: crate::PirWord::Wide(*limbs, true),
                    line,
                },
                Ty::Unknown,
            );
        }
        let (inner, ty) = self.lower_expr(expr);
        if matches!(op, UnaryOp::Neg | UnaryOp::Complement)
            && let Some(format) = self.word_format(expr)
        {
            let operation = crate::PirWord::Unary(op, Box::new(inner));
            return (
                PirExpr::Word {
                    format,
                    operation,
                    line,
                },
                Ty::Unknown,
            );
        }
        if matches!(op, UnaryOp::Complement)
            && let Some(narrow) = self.operand_bits(expr)
        {
            let value = PirExpr::Unary {
                line,
                op,
                expr: Box::new(inner),
            };
            return (super::bits::normalize(value, narrow), Ty::Int);
        }
        let out_ty = match op {
            UnaryOp::Not => Ty::Bool,
            UnaryOp::Complement => Ty::Int,
            UnaryOp::Neg => ty,
        };
        (
            PirExpr::Unary {
                line,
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
            Primary::WideInt(limbs, _, line) => (
                PirExpr::Word {
                    format: prpl_syntax::bitwise::IntFormat {
                        width: prpl_syntax::bitwise::Width::Hex,
                        signed: false,
                    },
                    operation: crate::PirWord::Wide(limbs, false),
                    line,
                },
                Ty::Unknown,
            ),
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
            Primary::Record(fields, line) => self.lower_record(fields, line),
        }
    }

    fn lower_as_expr(&mut self, expr: &Expr, ty: &TypeExpr, line: usize) -> (PirExpr, Ty) {
        let inner = if let Some(format) = self.declared_bits(ty)
            && let Some((limbs, negative, lit_line)) =
                prpl_syntax::bitwise::IntFormat::wide_literal(expr)
        {
            PirExpr::Word {
                format,
                operation: crate::PirWord::Wide(limbs, negative),
                line: lit_line,
            }
        } else if let Some(n) = self
            .declared_bits(ty)
            .and_then(|format| format.magnitude(expr))
        {
            PirExpr::Word {
                format: prpl_syntax::bitwise::IntFormat {
                    width: prpl_syntax::bitwise::Width::Double,
                    signed: false,
                },
                operation: crate::PirWord::Magnitude(n),
                line,
            }
        } else {
            self.lower_expr(expr).0
        };
        let target_ty = type_expr_to_ty(ty);
        (
            PirExpr::As {
                expr: Box::new(inner),
                target_ty: target_ty.clone(),
                target_name: self.cast_name(ty),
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

    fn lower_record(&mut self, fields: &[RecordFieldInit], line: usize) -> (PirExpr, Ty) {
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
        let mut value = PirExpr::RecordLit {
            fields: lowered,
            ty: Ty::Unknown,
        };
        if fields
            .iter()
            .any(|f| matches!(f, RecordFieldInit::Spread(_)))
            && let Some(plan) =
                prpl_syntax::range_guard::Guard::merged(fields, |e| self.inferred_guard(e))
        {
            value = super::stmt::checked_contract(value, plan, false, line);
        }
        (value, Ty::Unknown)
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
            OrAction::Default(e) => {
                let mut value = self.lower_expr(e).0;
                if let Some(guard) = prpl_syntax::range_guard::Guard::handled_result(
                    left,
                    |n| self.result_type(n),
                    |n| self.declarations.get(n).copied(),
                ) {
                    value = super::stmt::checked_contract(value, guard, false, line);
                }
                (value, PirOrAction::Default)
            }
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
                all_args.extend(self.lower_arguments(callee, Some(left), args));
                self.build_call_with_lowered_args(callee, all_args)
            }
            _ => self.build_call_with_lowered_args(right, vec![lhs]),
        }
    }

    fn lower_field(&mut self, value: &Expr, field: &str, line: usize) -> (PirExpr, Ty) {
        if !self.vars.contains_key("iso")
            && let Some((_, Some(code))) = prpl_check::soundness::registry::constant(value, field)
        {
            return (PirExpr::Text(code.to_owned()), Ty::Text);
        }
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
                line,
                base: Box::new(base_e),
                field: field.to_owned(),
                ty: Ty::Unknown,
            },
            Ty::Unknown,
        )
    }

    fn lower_index(&mut self, value: &Expr, indices: &[IndexItem], line: usize) -> (PirExpr, Ty) {
        let (base, bty) = self.lower_expr(value);
        let elem_ty = match &bty {
            Ty::List(e) => (**e).clone(),
            Ty::Record(_) | Ty::Unknown => Ty::Unknown,
            _ => Ty::Int,
        };
        if indices.len() == 1
            && let IndexItem::Single(e) = &indices[0]
        {
            let idx_expr = self.lower_expr(e).0;
            return (
                PirExpr::Index {
                    line,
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
                line,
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
        line: usize,
        item: Option<&(usize, Guard)>,
    ) -> (PirExpr, Ty) {
        let saved = self.vars.clone();
        let saved_validated = self.validated_types.clone();
        let mut lowered_params = Vec::with_capacity(params.len());
        let slots = self.parameter_slots(params.iter().map(|(pattern, _)| pattern));
        let mut body_stmts = Vec::new();
        for (i, ((pat, ty_opt), name)) in params.iter().zip(slots).enumerate() {
            let ty = ty_opt.as_ref().map_or(Ty::Unknown, type_expr_to_ty);
            let has_check = ty_opt.as_ref().is_some_and(|a| self.has_check(a));
            if let Some(annotation) = ty_opt.as_ref().filter(|_| has_check) {
                let checked = self.check_type_expr(
                    PirExpr::Var(name.clone(), ty.clone()),
                    annotation,
                    false,
                    line,
                );
                body_stmts.push(PirStmt::Expr(checked));
            }
            let guard = if has_check {
                None
            } else {
                ty_opt.as_ref().and_then(|annotation| {
                    prpl_syntax::range_guard::Guard::compile(annotation, |n| {
                        self.declarations.get(n).copied()
                    })
                })
            };
            let guard = guard.or_else(|| {
                item.filter(|(index, _)| *index == i)
                    .map(|(_, g)| g.clone())
            });
            if let Some(plan) = &guard {
                body_stmts.push(PirStmt::Expr(super::stmt::checked_contract(
                    PirExpr::Var(name.clone(), ty.clone()),
                    plan.clone(),
                    false,
                    line,
                )));
            }
            if let Pattern::Ident(param) = pat {
                if param != "_" {
                    self.vars.insert(name.clone(), ty.clone());
                    if let Some(annotation) = ty_opt.as_ref().filter(|_| has_check) {
                        self.record_validated_type(&name, annotation, false);
                    }
                }
            } else {
                self.unpack_parameter(&name, pat, &ty, &mut body_stmts);
            }
            if let Some(plan) = guard {
                plan.bind(pat, &mut |n, part| self.vars.set_guard(n, part));
            }
            lowered_params.push((name, ty));
        }
        let saved_return_check = self.return_check_ty.take();
        let saved_yield_check = self.yield_check_ty.take();
        let (pir_body, ret_ty) = match body {
            LambdaBody::Expr(e) => {
                let (le, lt) = self.lower_expr(e);
                (vec![PirStmt::Return(Some(le))], lt)
            }
            LambdaBody::Block(b) => (self.lower_function_block(b, None, None, None), Ty::Unknown),
        };
        self.return_check_ty = saved_return_check;
        self.yield_check_ty = saved_yield_check;
        body_stmts.extend(pir_body);
        self.vars = saved;
        self.validated_types = saved_validated;
        (
            PirExpr::Lambda {
                params: lowered_params,
                body: body_stmts,
                ret_ty: ret_ty.clone(),
            },
            ret_ty,
        )
    }

    fn lower_binary(&mut self, op: BinOp, left: &Expr, right: &Expr, line: usize) -> (PirExpr, Ty) {
        let (l, lt) = self.lower_expr(left);
        let (r, _) = self.lower_expr(right);
        if (matches!(op, BinOp::Bit(_))
            || op.is_comparison()
            || (op.is_arithmetic() && op != BinOp::Div))
            && let Some(format) = self.word_format(left)
        {
            let operation = crate::PirWord::Binary(op, Box::new(l), Box::new(r));
            let ty = if op.is_comparison() {
                Ty::Bool
            } else {
                Ty::Unknown
            };
            return (
                PirExpr::Word {
                    format,
                    operation,
                    line,
                },
                ty,
            );
        }
        if let BinOp::Bit(bit) = op
            && let Some(narrow) = self.operand_bits(left)
        {
            return (super::bits::lower(bit, narrow, l, r, line), Ty::Int);
        }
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
                line,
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
        let lowered_args = self.lower_arguments(callee, None, args);
        self.build_call_with_lowered_args(callee, lowered_args)
    }

    fn lower_arguments(
        &mut self,
        callee: &Expr,
        head: Option<&Expr>,
        args: &[(bool, Expr)],
    ) -> Vec<PirExpr> {
        let builtin = matches!(callee, Expr::Ident { name, .. }
            if !self.checked.functions.contains_key(name) && !self.vars.contains_key(name));
        let item = Guard::callback_item(callee, head, args, builtin, |source| {
            self.inferred_guard(source)
        });
        args.iter()
            .enumerate()
            .map(|(i, (spread, a))| {
                let e = if i + 1 == args.len()
                    && let Expr::Lambda { params, body, line } = a
                {
                    self.lower_lambda(params, body, *line, item.as_ref()).0
                } else {
                    self.lower_expr(a).0
                };
                if *spread {
                    PirExpr::Spread(Box::new(e))
                } else {
                    e
                }
            })
            .collect()
    }

    // Resolution replaces a standard alias with its module name. Preserve the path
    // when an unrelated local has that name, without reclassifying local methods.
    fn method_receiver(&mut self, value: &Expr) -> PirExpr {
        if let Expr::Ident {
            name,
            span: Some(span),
            ..
        } = value
            && self.vars.contains_key(name)
            && self
                .standard_receivers
                .get(name.as_str())
                .is_some_and(|refs| refs.contains(span))
        {
            return PirExpr::Var(format!("std/{name}"), Ty::Unknown);
        }
        self.lower_expr(value).0
    }

    fn build_call_with_lowered_args(&mut self, callee: &Expr, args: Vec<PirExpr>) -> (PirExpr, Ty) {
        match callee {
            // Only a collision needs an indirect call to hide the global declaration
            // (including its return type and mutable-argument calling convention).
            Expr::Ident { name, line, .. }
                if !self.vars.contains_key(name) || !self.checked.functions.contains_key(name) =>
            {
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
            Expr::Field {
                value, field, line, ..
            } => {
                let recv = self.method_receiver(value);
                let ret_ty = infer_method_ret_ty(value, field);
                let call = PirExpr::MethodCall {
                    line: *line,
                    receiver: Box::new(recv),
                    method: field.clone(),
                    args,
                    ret_ty: ret_ty.clone(),
                };
                if matches!(field.as_str(), "push" | "concat")
                    && let Some(guard) = self
                        .inferred_guard(value)
                        .and_then(prpl_syntax::range_guard::Guard::sequence)
                {
                    return (super::stmt::checked_method(call, &guard, *line), ret_ty);
                }
                (call, ret_ty)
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
            ("sparse", "matvec") | ("stats", "zscore") => return Ty::List(Box::new(Ty::Float)),
            ("stats", "linregress" | "ttest_ind" | "pearsonr") => return Ty::Unknown,
            ("math" | "stats", _)
            | ("linalg", "norm" | "det")
            | ("plot", "linear_scale" | "log_scale") => return Ty::Float,
            ("spatial", "cdist") | ("ndimage", "gaussian_filter") | ("linalg", "cholesky") => {
                return Ty::List(Box::new(Ty::List(Box::new(Ty::Float))));
            }
            ("plot", "save_svg" | "show") | ("frame", "to_csv") => return Ty::Text,
            ("frame", "values" | "Index") => return Ty::List(Box::new(Ty::Unknown)),
            ("signal", "find_peaks")
            | ("plot", "save_png")
            | ("frame", "positions" | "to_parquet")
            | ("array", "words" | "save" | "quantize_sq8") => {
                return Ty::List(Box::new(Ty::Int));
            }
            ("frame", "isna") | ("array", "isnan" | "isfinite") => {
                return Ty::List(Box::new(Ty::Bool));
            }
            ("linalg", "solve")
            | ("signal", "convolve" | "fftconvolve" | "correlate")
            | ("fft", "irfft")
            | ("array", "uniform" | "normal") => {
                return Ty::List(Box::new(Ty::Float));
            }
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
