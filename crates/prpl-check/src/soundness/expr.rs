use super::LocalBindings;
use super::types::{is_type_compatible, lower_sound_ty_ctx, std_module_has_member};
use super::{EvalScope, SoundTy, SoundnessCtx};
use crate::units::{ArrayShape, ShapeDim, UnitDim};
use prpl_syntax::ast::{
    BinOp, Block, Expr, ForKind, IndexItem, OrAction, Pattern, RecordFieldInit, Stmt, UnaryOp,
};
use prpl_syntax::primary::Primary;
use std::collections::{BTreeMap, BTreeSet};

impl SoundnessCtx<'_> {
    pub(super) fn infer_expr(
        &mut self,
        expr: &Expr,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        match expr {
            Expr::Unary { op, expr, line } => self.infer_unary(*op, expr, *line, env, scope),
            Expr::Field {
                value,
                field,
                line,
                span,
            } => self.infer_field(value, field, *line, *span, env, scope),
            Expr::Index {
                value,
                indices,
                line,
            } => self.infer_index(value, indices, *line, env, scope),
            Expr::Pipe { left, right, .. } => self.infer_pipe(left, right, env, scope),
            Expr::As { expr, ty, line, .. } => {
                self.check_record_args(ty, *line);
                let _ = self.infer_expr(expr, env, scope);
                let empty_tp = BTreeSet::new();
                SoundTy::Result(
                    Box::new(lower_sound_ty_ctx(
                        ty,
                        &self.enums,
                        &self.records,
                        &empty_tp,
                    )),
                    "ValidationError".to_owned(),
                )
            }
            Expr::Is { expr, target, line } => {
                self.infer_expr(expr, env, scope);
                self.check_type_test(target, *line);
                SoundTy::Bool
            }
            Expr::Or { left, action, line } => self.infer_or(left, action, *line, env, scope),
            Expr::Binary {
                op,
                left,
                right,
                line,
            } => self.infer_binary(*op, left, right, *line, env, scope),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let _ = self.infer_expr(cond, env, scope);
                let t = self.infer_expr(then_expr, env, scope);
                let e = self.infer_expr(else_expr, env, scope);
                if t == e { t } else { SoundTy::Unknown }
            }
            Expr::Call { callee, args, line } => self.infer_call(callee, args, *line, env, scope),
            Expr::For { kind, body, .. } => self.infer_for(kind, body, env, scope),
            Expr::Lambda { .. } | Expr::Range { .. } => SoundTy::Unknown,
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
                self.infer_primary(value, env, scope)
            }
        }
    }

    fn check_type_test(&mut self, target: &prpl_syntax::ast::IsTarget, line: usize) {
        if let prpl_syntax::ast::IsTarget::Named { path, .. } = target
            && let [name] = path.as_slice()
            && let Some(record) = self.records.get(name)
            && !record.supports_type_test
        {
            self.diags.push(prpl_diag::expressions::record_type_test(
                self.file, line, name,
            ));
        }
    }

    fn infer_primary(
        &mut self,
        value: Primary<'_>,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        match value {
            Primary::Int(value, _) => SoundTy::Int(Some(value), Some(value)),
            Primary::Float(_, unit) => {
                let dim = unit
                    .and_then(|u| UnitDim::parse(u).ok())
                    .unwrap_or_default();
                SoundTy::Float(dim)
            }
            Primary::Decimal(_) => SoundTy::Decimal,
            Primary::Bool(_) => SoundTy::Bool,
            Primary::Null => SoundTy::Null,
            Primary::Text(parts, _) => {
                for part in parts {
                    if let prpl_syntax::ast::StrPart::Interp(expr) = part {
                        self.infer_expr(expr, env, scope);
                    }
                }
                SoundTy::Text
            }
            Primary::Name(name, _) => env.get(name).cloned().unwrap_or(SoundTy::Unknown),
            Primary::List(items, line) => self.infer_list(items, line, env, scope),
            Primary::Record(fields, _) => self.infer_record(fields, env, scope),
        }
    }

    fn infer_unary(
        &mut self,
        op: UnaryOp,
        expr: &Expr,
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let inner = self.infer_expr(expr, env, scope);
        match op {
            UnaryOp::Not => SoundTy::Bool,
            UnaryOp::Neg => {
                if !matches!(
                    inner,
                    SoundTy::Int(_, _)
                        | SoundTy::Float(_)
                        | SoundTy::Decimal
                        | SoundTy::Generic(_)
                        | SoundTy::Unknown
                ) {
                    self.diags
                        .push(prpl_diag::expressions::unary_minus(self.file, line));
                    return SoundTy::Unknown;
                }
                if let SoundTy::Int(lo, hi) = inner {
                    SoundTy::Int(hi.map(i64::saturating_neg), lo.map(i64::saturating_neg))
                } else {
                    inner
                }
            }
        }
    }

    fn infer_list(
        &mut self,
        items: &[(bool, Expr)],
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let mut elem_ty = SoundTy::Unknown;
        for (is_spread, item) in items {
            let raw_t = self.infer_expr(item, env, scope);
            let unwrapped = if *is_spread {
                match raw_t {
                    SoundTy::List(inner) | SoundTy::Array(inner, _) => *inner,
                    other => other,
                }
            } else {
                raw_t
            };
            let t = widen_list_elem_ty(unwrapped);
            if elem_ty == SoundTy::Unknown {
                elem_ty = t;
            } else if let Some(join) = Self::join_record_elements(&elem_ty, &t) {
                elem_ty = join;
            } else if t != SoundTy::Unknown
                && !matches!((&elem_ty, &t), (SoundTy::Int(_, _), SoundTy::Int(_, _)))
                && !is_type_compatible(&t, &elem_ty, false)
                && !is_type_compatible(&elem_ty, &t, false)
            {
                self.diags
                    .push(prpl_diag::expressions::list_element_type(self.file, line));
            }
        }
        SoundTy::List(Box::new(elem_ty))
    }

    fn join_record_elements(left: &SoundTy, right: &SoundTy) -> Option<SoundTy> {
        if left == right || !matches!(right, SoundTy::Record { .. }) {
            return None;
        }
        let mut members = match left {
            SoundTy::Record { .. } => vec![left.clone()],
            SoundTy::Union(members) => members.clone(),
            _ => return None,
        };
        if members.contains(right) {
            return Some(left.clone());
        }
        members.push(right.clone());
        Some(SoundTy::Union(members))
    }

    fn infer_record(
        &mut self,
        fields: &[RecordFieldInit],
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let mut map = BTreeMap::new();
        let mut has_spread = false;
        for f in fields {
            match f {
                RecordFieldInit::Spread(e) => {
                    has_spread = true;
                    let _ = self.infer_expr(e, env, scope);
                }
                RecordFieldInit::Field { name, value } => {
                    let ft = self.infer_expr(value, env, scope);
                    map.insert(name.clone(), ft);
                }
            }
        }
        if has_spread {
            SoundTy::Unknown
        } else {
            SoundTy::Record {
                name: None,
                fields: map,
                nominal: false,
            }
        }
    }

    fn infer_field(
        &mut self,
        value: &Expr,
        field: &str,
        line: usize,
        span: Option<prpl_diag::Span>,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        if let Expr::Ident { name: mod_name, .. } = value
            && self.used_std.contains(mod_name)
            && !std_module_has_member(mod_name, field)
        {
            self.diags.push(prpl_diag::expressions::unknown_std_export(
                self.file, line, mod_name, field,
            ));
            return SoundTy::Unknown;
        }
        let base_ty = self.infer_expr(value, env, scope);
        if let Some((query, result)) = &mut self.field_query
            && field == *query
        {
            *result = Some(base_ty.clone());
        }
        if matches!(base_ty, SoundTy::Result(_, _)) {
            self.diags
                .push(prpl_diag::expressions::unhandled_result_field(
                    self.file, line,
                ));
            return SoundTy::Unknown;
        }
        let record = match &base_ty {
            SoundTy::AppliedRecord(record, _) => record.as_ref(),
            other => other,
        };
        if let SoundTy::Union(parts) = record {
            let mut types = parts.iter().map(|part| match part {
                SoundTy::Record { fields, .. } => record_property(fields, field),
                _ => None,
            });
            if let Some(Some(first)) = types.next()
                && types.all(|ty| ty.as_ref() == Some(&first))
            {
                return first;
            }
            self.diags.push(prpl_diag::expressions::field_narrowing(
                self.file, line, field,
            ));
            return SoundTy::Unknown;
        }
        if let SoundTy::Record { fields, name, .. } = record {
            if let Some(ty) = record_property(fields, field) {
                return ty;
            }
            if let Some(name) = name {
                self.diags.push(crate::missing_record_field(
                    self.file, line, name, field, span,
                ));
            }
        }
        SoundTy::Unknown
    }

    fn infer_index(
        &mut self,
        value: &Expr,
        indices: &[IndexItem],
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let base_ty = self.infer_expr(value, env, scope);
        for (axis, idx) in indices.iter().enumerate() {
            if let IndexItem::Single(idx_expr) = idx {
                let _ = self.infer_expr(idx_expr, env, scope);
                self.check_static_array_bounds(&base_ty, axis, idx_expr, line);
            }
        }
        let has_slice = indices
            .iter()
            .any(|idx| matches!(idx, IndexItem::Slice { .. }));
        resolve_indexed_type(base_ty, indices, has_slice)
    }

    fn check_static_array_bounds(
        &mut self,
        base_ty: &SoundTy,
        axis: usize,
        idx_expr: &Expr,
        line: usize,
    ) {
        if let SoundTy::Array(_, shape) = base_ty
            && let Expr::Int { value: iv, .. } = idx_expr
            && let Some(ShapeDim::Fixed(dim_len)) = shape.dims.get(axis)
            && (*iv < 0 || usize::try_from(*iv).is_ok_and(|u| u >= *dim_len))
        {
            self.diags.push(prpl_diag::expressions::axis_index(
                self.file,
                line,
                axis,
                *iv,
                *dim_len,
                dim_len.saturating_sub(1),
            ));
        }
    }

    fn infer_pipe(
        &mut self,
        left: &Expr,
        right: &Expr,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        if let Expr::Call {
            callee,
            args,
            line: cline,
        } = right
        {
            let mut piped = Vec::with_capacity(args.len() + 1);
            piped.push((false, left.clone()));
            piped.extend(args.iter().cloned());
            return self.infer_call(callee, &piped, *cline, env, scope);
        }
        self.infer_expr(left, env, scope);
        self.infer_expr(right, env, scope)
    }

    fn infer_or(
        &mut self,
        left: &Expr,
        action: &OrAction,
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let left_ty = self.infer_expr(left, env, scope);
        let base = match &left_ty {
            SoundTy::Result(ok, err_name) => {
                if let OrAction::Default(_) = action
                    && self.enums.contains_key(err_name)
                {
                    self.diags.push(prpl_diag::expressions::hidden_error(
                        self.file, line, err_name,
                    ));
                }
                ok.as_ref().clone()
            }
            SoundTy::Optional(ok) => ok.as_ref().clone(),
            other => other.clone(),
        };
        if let OrAction::Default(def) = action {
            let def_ty = self.infer_expr(def, env, scope);
            let both_ints = matches!((&def_ty, &base), (SoundTy::Int(_, _), SoundTy::Int(_, _)));
            if base != SoundTy::Unknown
                && def_ty != SoundTy::Unknown
                && !both_ints
                && !is_type_compatible(&def_ty, &base, false)
            {
                self.diags
                    .push(prpl_diag::expressions::fallback_type(self.file, line));
            }
        }
        base
    }

    fn infer_for(
        &mut self,
        kind: &ForKind,
        body: &Block,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let mut inner_env = env.clone();
        let mut outer_set = scope.cap_outer.cloned().unwrap_or_default();
        let next_cap = if let ForKind::Each { pat, iter, cap } = kind {
            let iter_ty = self.infer_expr(iter, env, scope);
            if let Pattern::Ident(name) = pat {
                let elem_ty = match iter_ty {
                    SoundTy::List(inner) => *inner,
                    SoundTy::Text => SoundTy::Text,
                    _ => SoundTy::Unknown,
                };
                inner_env.insert(name.clone(), elem_ty);
            }
            if cap.is_some() {
                outer_set.extend(env.keys().cloned());
                Some(outer_set)
            } else {
                scope.cap_outer.cloned()
            }
        } else {
            scope.cap_outer.cloned()
        };
        self.check_block(body, &mut inner_env, scope.with_cap(next_cap.as_ref()));
        if body.stmts.iter().any(|s| matches!(s, Stmt::Yield { .. })) {
            SoundTy::List(Box::new(SoundTy::Unknown))
        } else {
            SoundTy::Void
        }
    }

    fn infer_binary(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let lt = self.infer_expr(left, env, scope);
        let rt = self.infer_expr(right, env, scope);
        if self.check_invalid_binary_operands(op, &lt, &rt, line) {
            return SoundTy::Unknown;
        }
        if let (SoundTy::Float(u1), SoundTy::Float(u2)) = (&lt, &rt) {
            return self.infer_float_unit_binary(op, u1, u2, line);
        }
        if let (SoundTy::Array(e1, s1), SoundTy::Array(_, s2)) = (&lt, &rt) {
            return self.infer_array_broadcast_binary(e1, s1, s2, line);
        }
        if let (SoundTy::Int(l1, h1), SoundTy::Int(l2, h2)) = (&lt, &rt) {
            return infer_int_interval_binary(op, (*l1, *h1), (*l2, *h2));
        }
        if matches!(lt, SoundTy::Decimal) || matches!(rt, SoundTy::Decimal) {
            return if is_bool_binop(op) {
                SoundTy::Bool
            } else {
                SoundTy::Decimal
            };
        }
        if is_bool_binop(op) {
            return SoundTy::Bool;
        }
        if matches!(op, BinOp::Mul | BinOp::Div | BinOp::Pow)
            && (matches!(lt, SoundTy::Unknown) || matches!(rt, SoundTy::Unknown))
        {
            return SoundTy::Unknown;
        }
        lt
    }

    fn check_invalid_binary_operands(
        &mut self,
        op: BinOp,
        lt: &SoundTy,
        rt: &SoundTy,
        line: usize,
    ) -> bool {
        let is_null_cmp = matches!(op, BinOp::Eq | BinOp::Ne)
            && (matches!(lt, SoundTy::Null) || matches!(rt, SoundTy::Null));
        if !is_null_cmp
            && (matches!(lt, SoundTy::Optional(_)) || matches!(rt, SoundTy::Optional(_)))
        {
            self.diags
                .push(prpl_diag::expressions::unchecked_optional(self.file, line));
            return true;
        }
        if matches!(lt, SoundTy::Result(_, _)) || matches!(rt, SoundTy::Result(_, _)) {
            self.diags
                .push(prpl_diag::expressions::unhandled_result(self.file, line));
            return true;
        }
        if matches!(lt, SoundTy::Data) || matches!(rt, SoundTy::Data) {
            self.diags
                .push(prpl_diag::expressions::opaque_data(self.file, line));
            return true;
        }
        if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div)
            && matches!(lt, SoundTy::Int(..) | SoundTy::Float(_))
            && matches!(rt, SoundTy::Text | SoundTy::Bool)
        {
            self.diags
                .push(prpl_diag::expressions::incompatible_operands(
                    self.file, line,
                ));
            return true;
        }
        false
    }

    fn infer_array_broadcast_binary(
        &mut self,
        elem: &SoundTy,
        s1: &ArrayShape,
        s2: &ArrayShape,
        line: usize,
    ) -> SoundTy {
        match s1.broadcast(s2) {
            Ok(shape) => SoundTy::Array(Box::new(elem.clone()), shape),
            Err(why) => {
                self.diags.push(prpl_diag::expressions::static_array_shape(
                    self.file, line, why,
                ));
                SoundTy::Unknown
            }
        }
    }

    fn infer_float_unit_binary(
        &mut self,
        op: BinOp,
        u1: &UnitDim,
        u2: &UnitDim,
        line: usize,
    ) -> SoundTy {
        match op {
            BinOp::Add
            | BinOp::Sub
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge => {
                if u1 != u2 {
                    self.diags.push(prpl_diag::expressions::unit_mismatch(
                        self.file,
                        line,
                        &u1.format_canonical(),
                        &u2.format_canonical(),
                    ));
                }
                if matches!(op, BinOp::Add | BinOp::Sub) {
                    SoundTy::Float(u1.clone())
                } else {
                    SoundTy::Bool
                }
            }
            BinOp::Mul => SoundTy::Float(u1.mul(u2)),
            BinOp::Div => SoundTy::Float(u1.div(u2)),
            _ => SoundTy::Float(u1.clone()),
        }
    }
}

fn record_property(fields: &BTreeMap<String, SoundTy>, field: &str) -> Option<SoundTy> {
    fields.get(field).cloned().or_else(|| match field {
        "len" => Some(SoundTy::Int(None, None)),
        "keys" => Some(SoundTy::List(Box::new(SoundTy::Text))),
        "values" => Some(SoundTy::List(Box::new(SoundTy::Unknown))),
        _ => None,
    })
}

fn widen_list_elem_ty(ty: SoundTy) -> SoundTy {
    match ty {
        SoundTy::Int(_, _) => SoundTy::Int(None, None),
        SoundTy::Record {
            name,
            fields,
            nominal,
        } => SoundTy::Record {
            name,
            fields: fields
                .into_iter()
                .map(|(k, v)| {
                    (
                        k,
                        match v {
                            SoundTy::Int(_, _) => SoundTy::Int(None, None),
                            other => other,
                        },
                    )
                })
                .collect(),
            nominal,
        },
        other => other,
    }
}

fn resolve_indexed_type(base_ty: SoundTy, indices: &[IndexItem], has_slice: bool) -> SoundTy {
    match base_ty {
        SoundTy::List(elem) => {
            if has_slice {
                SoundTy::List(elem)
            } else {
                *elem
            }
        }
        SoundTy::Array(elem, shape) => {
            if has_slice {
                let rem_dims: Vec<ShapeDim> = indices
                    .iter()
                    .enumerate()
                    .filter_map(|(axis, idx)| {
                        if matches!(idx, IndexItem::Slice { .. }) {
                            shape.dims.get(axis).cloned()
                        } else {
                            None
                        }
                    })
                    .collect();
                SoundTy::Array(elem, ArrayShape { dims: rem_dims })
            } else {
                *elem
            }
        }
        _ => SoundTy::Unknown,
    }
}

fn infer_int_interval_binary(
    op: BinOp,
    (l1, h1): (Option<i64>, Option<i64>),
    (l2, h2): (Option<i64>, Option<i64>),
) -> SoundTy {
    if is_bool_binop(op) {
        return SoundTy::Bool;
    }
    match op {
        BinOp::Add => SoundTy::Int(
            l1.zip(l2).map(|(a, b)| a.saturating_add(b)),
            h1.zip(h2).map(|(a, b)| a.saturating_add(b)),
        ),
        BinOp::Sub => SoundTy::Int(
            l1.zip(h2).map(|(a, b)| a.saturating_sub(b)),
            h1.zip(l2).map(|(a, b)| a.saturating_sub(b)),
        ),
        BinOp::Mul => {
            if let (Some(a), Some(b), Some(c), Some(d)) = (l1, h1, l2, h2) {
                let corners = [
                    a.saturating_mul(c),
                    a.saturating_mul(d),
                    b.saturating_mul(c),
                    b.saturating_mul(d),
                ];
                let lo = corners.into_iter().min();
                let hi = corners.into_iter().max();
                SoundTy::Int(lo, hi)
            } else {
                SoundTy::Int(None, None)
            }
        }
        _ => SoundTy::Int(None, None),
    }
}

fn is_bool_binop(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or
    )
}
