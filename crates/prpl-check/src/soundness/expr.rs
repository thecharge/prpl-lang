use super::LocalBindings;
use super::types::{is_type_compatible, lower_sound_ty_ctx, std_module_has_member};
use super::{EvalScope, SoundTy, SoundnessCtx};
use crate::units::{ArrayShape, ShapeDim, UnitDim};
use prpl_syntax::ast::{
    BinOp, Block, Expr, ForKind, IndexItem, OrAction, Pattern, RecordFieldInit, UnaryOp,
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
        let ty = self.infer_expr_inner(expr, env, scope);
        self.stats.record(expr, &ty);
        ty
    }

    fn infer_expr_inner(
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
            } => env.present.read(
                expr,
                self.infer_field(value, field, *line, *span, env, scope),
            ),
            Expr::Index {
                value,
                indices,
                line,
            } => env
                .present
                .read(expr, self.infer_index(value, indices, *line, env, scope)),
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
            Expr::Or { .. } => self.infer_or(expr, env, scope),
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
            } => self.infer_ternary(cond, then_expr, else_expr, env, scope),
            Expr::Call { callee, args, line } => self.infer_call(callee, args, *line, env, scope),
            Expr::For { kind, body, .. } => self.infer_for(kind, body, env, scope),
            Expr::Lambda { params, body, .. } => {
                self.check_lambda_body(params, body, &[], env, scope)
            }
            Expr::Range { start, end, .. } => {
                self.infer_expr(start, env, scope);
                self.infer_expr(end, env, scope);
                SoundTy::Unknown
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
                self.infer_primary(value, env, scope)
            }
        }
    }

    fn check_type_test(&mut self, target: &prpl_syntax::ast::IsTarget, line: usize) {
        if let prpl_syntax::ast::IsTarget::Named { path, .. } = target {
            if let [name] = path.as_slice()
                && let Some(record) = self.records.get(name)
                && !record.supports_type_test
            {
                self.diags.push(prpl_diag::expressions::record_type_test(
                    self.file, line, name,
                ));
            }
            if let [enum_name, variant] = path.as_slice()
                && let Some(variants) = self.enums.get(enum_name)
                && !variants.contains(variant)
            {
                self.diags.push(prpl_diag::soundness::unknown_enum_variant(
                    self.file, line, enum_name, variant,
                ));
            }
        }
    }

    fn infer_ternary(
        &mut self,
        cond: &Expr,
        then_expr: &Expr,
        else_expr: &Expr,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let _ = self.infer_expr(cond, env, scope);
        let yes = env.assuming(cond, true);
        let no = env.assuming(cond, false);
        let t = self.infer_expr(then_expr, &yes, scope);
        let e = self.infer_expr(else_expr, &no, scope);
        env.present.intersect(&yes.present);
        env.present.intersect(&no.present);
        super::sequences::join(t, e)
    }

    fn infer_primary(
        &mut self,
        value: Primary<'_>,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        match value {
            Primary::Int(value, _) => SoundTy::Int(Some(value), Some(value)),
            Primary::WideInt(_, _, _) => SoundTy::Int(None, None),
            Primary::Float(_, unit) => SoundTy::Float(self.parse_float_unit(unit)),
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
            Primary::Name(name, line) if !env.contains_key(name) => self.function_value(name, line),
            Primary::Name(name, _) => env.present.binding(name, env.get(name)),
            Primary::List(items, line) => self.infer_list(items, line, env, scope),
            Primary::Record(fields, line) => self.infer_record(fields, line, env, scope),
        }
    }

    fn parse_float_unit(&mut self, unit: Option<&str>) -> UnitDim {
        let Some(u) = unit else {
            return UnitDim::default();
        };
        UnitDim::parse(u).unwrap_or_else(|_| {
            self.diags
                .push(prpl_diag::soundness::unknown_unit(self.file, 1, u));
            UnitDim::default()
        })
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
            UnaryOp::Complement => self.integer_operands(&[&inner], line),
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
            } else if let Some(join) = Self::join_optional_elements(&elem_ty, &t) {
                elem_ty = join;
            } else if let Some(join) = Self::join_record_elements(&elem_ty, &t) {
                elem_ty = join;
            } else if t != SoundTy::Unknown
                && !matches!((&elem_ty, &t), (SoundTy::Int(_, _), SoundTy::Int(_, _)))
                && !is_type_compatible(&t, &elem_ty, false)
                && !is_type_compatible(&elem_ty, &t, false)
            {
                if scope.allow_mixed_list {
                    elem_ty = SoundTy::Any;
                } else {
                    self.diags
                        .push(prpl_diag::expressions::list_element_type(self.file, line));
                }
            }
        }
        SoundTy::List(Box::new(elem_ty))
    }

    // A gap widens the entire list, even when it follows a non-null sample.
    fn join_optional_elements(left: &SoundTy, right: &SoundTy) -> Option<SoundTy> {
        use SoundTy::{Null, Optional, Unknown};
        match (left, right) {
            (Null, Null | Unknown) | (Unknown, Null) => None,
            (Null, value @ Optional(_)) | (value @ Optional(_), Null) => Some(value.clone()),
            (Null, value) | (value, Null) => Some(Optional(Box::new(value.clone()))),
            (value, Optional(inner)) if is_type_compatible(value, inner, false) => {
                Some(right.clone())
            }
            _ => None,
        }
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
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let mut map = BTreeMap::new();
        let mut explicit = BTreeSet::new();
        let mut unresolved = false;
        let mut index = None;
        let mut optional = BTreeSet::new();
        for f in fields {
            match f {
                RecordFieldInit::Spread(e) => {
                    let spread = self.infer_expr(e, env, scope);
                    unresolved |=
                        !super::indexed::spread(&mut map, &mut optional, &mut index, spread);
                }
                RecordFieldInit::Field { name, value } => {
                    if !explicit.insert(name.as_str()) {
                        self.diags
                            .push(prpl_diag::soundness::duplicate_record_field(
                                self.file, line, name,
                            ));
                    }
                    let ft = self.infer_expr(value, env, scope);
                    optional.remove(name);
                    map.insert(name.clone(), ft);
                }
            }
        }
        if unresolved {
            SoundTy::Unknown
        } else if index.is_some() || !optional.is_empty() {
            SoundTy::Indexed {
                fields: map,
                optional,
                value: index,
                projection: std::sync::Arc::default(),
            }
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
        if self.used_std.contains("iso")
            && !env.contains_key("iso")
            && let Some((namespace, code)) = super::registry::constant(value, field)
        {
            if let Some(code) = code {
                return SoundTy::TextValue(code.to_owned());
            }
            self.diags
                .push(prpl_diag::expressions::unknown_registry_code(
                    self.file, line, namespace, field,
                ));
            return SoundTy::Unknown;
        }
        if let Expr::Ident {
            name: mod_name,
            span: source,
            ..
        } = value
            && self.used_std.contains(mod_name)
            && (!env.contains_key(mod_name) || self.alias_reference(mod_name, *source))
            && !std_module_has_member(mod_name, field)
        {
            self.diags.push(prpl_diag::expressions::unknown_std_export(
                self.file, line, mod_name, field,
            ));
            return SoundTy::Unknown;
        }
        if let Some(ty) = self.infer_enum_field(value, field, line, env) {
            return ty;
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
        self.resolve_field(record, field, line, span)
    }

    fn infer_enum_field(
        &mut self,
        value: &Expr,
        field: &str,
        line: usize,
        env: &LocalBindings,
    ) -> Option<SoundTy> {
        let Expr::Ident {
            name: enum_name, ..
        } = value
        else {
            return None;
        };
        if env.contains_key(enum_name) {
            return None;
        }
        let variants = self.enums.get(enum_name)?;
        if !variants.contains(field) {
            self.diags.push(prpl_diag::soundness::unknown_enum_variant(
                self.file, line, enum_name, field,
            ));
            return Some(SoundTy::Unknown);
        }
        if let Some(payload) = self
            .enum_payloads
            .get(&(enum_name.clone(), field.to_owned()))
            && !payload.is_empty()
        {
            self.diags.push(prpl_diag::soundness::missing_enum_payload(
                self.file,
                line,
                enum_name,
                field,
                payload.len(),
            ));
        }
        Some(SoundTy::Enum(enum_name.clone()))
    }

    pub(super) fn alias_reference(&self, name: &str, source: Option<prpl_syntax::Span>) -> bool {
        source.is_some_and(|span| {
            self.standard_receivers
                .get(name)
                .is_some_and(|refs| refs.contains(&span))
        })
    }

    fn resolve_field(
        &mut self,
        record: &SoundTy,
        field: &str,
        line: usize,
        span: Option<prpl_diag::Span>,
    ) -> SoundTy {
        if let SoundTy::Optional(inner) = record {
            let target = match inner.as_ref() {
                SoundTy::AppliedRecord(rec, _) => rec.as_ref(),
                other => other,
            };
            let ty = self.resolve_field(target, field, line, span);
            return match ty {
                SoundTy::Optional(_) | SoundTy::Null => ty,
                other => SoundTy::Optional(Box::new(other)),
            };
        }
        if matches!(record, SoundTy::Null) {
            return SoundTy::Null;
        }
        if let SoundTy::Union(parts) = record {
            if let Some(ty) = super::indexed::union_property(parts, field) {
                return ty;
            }
            self.diags.push(prpl_diag::expressions::field_narrowing(
                self.file, line, field,
            ));
            return SoundTy::Unknown;
        }
        self.check_map_access(record, Some(field), line, false);
        if let Some(ty) = super::indexed::read(record, Some(field)) {
            return ty;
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
            return SoundTy::Unknown;
        }
        match super::indexed::scalar_property(record, field) {
            super::indexed::ScalarProp::Valid(ty) => return ty,
            super::indexed::ScalarProp::Unknown => {
                self.diags.push(crate::missing_record_field(
                    self.file,
                    line,
                    &super::types::describe_sound_ty(record),
                    field,
                    span,
                ));
            }
            super::indexed::ScalarProp::NotScalar => {}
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
        if let [IndexItem::Single(key)] = indices
            && let Some(ty) = self.record_index(&base_ty, key, env, scope, line, false)
        {
            return ty;
        }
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
        if let Expr::Ident { line, .. } | Expr::Field { line, .. } = right {
            return self.infer_call(right, &[(false, left.clone())], *line, env, scope);
        }
        self.infer_expr(left, env, scope);
        self.infer_expr(right, env, scope)
    }

    pub(super) fn check_lambda_body(
        &mut self,
        params: &[(Pattern, Option<prpl_syntax::ast::TypeExpr>)],
        body: &prpl_syntax::ast::LambdaBody,
        expected: &[SoundTy],
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        use prpl_syntax::ast::LambdaBody;
        let mut local = env.clone();
        local.present.clear();
        local.writable.clear();
        let mut inputs = Vec::with_capacity(params.len());
        for (i, (pat, annotation)) in params.iter().enumerate() {
            let ty = annotation.as_ref().map_or_else(
                || expected.get(i).cloned().unwrap_or(SoundTy::Unknown),
                |ty| lower_sound_ty_ctx(ty, &self.enums, &self.records, &BTreeSet::new()),
            );
            inputs.push(ty.clone());
            super::patterns::bind_pattern(&mut local, pat, ty);
        }
        let returns = super::sequences::Output::default();
        let scope = EvalScope {
            returns: Some(&returns),
            yields: None,
            ..scope
        };
        let result = match body {
            LambdaBody::Expr(value) => self.infer_expr(value, &local, scope),
            LambdaBody::Block(block) => {
                let outer = self.current_ret.take();
                self.check_block(block, &mut local, scope);
                self.current_ret = outer;
                if !self.returns_on_all_paths(block, &local) {
                    returns.observe(SoundTy::Void);
                }
                returns.finish().unwrap_or(SoundTy::Void)
            }
        };
        SoundTy::Callback(inputs, Box::new(result))
    }

    fn infer_or(&mut self, expr: &Expr, env: &LocalBindings, scope: EvalScope<'_>) -> SoundTy {
        let Expr::Or {
            left,
            action,
            line,
            boundary,
        } = expr
        else {
            unreachable!()
        };
        let line = *line;
        // A presence test can remove absence from a read, but cannot change
        // the declared kind of an operator on that read.
        let left_ty = match left.as_ref() {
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
            _ => self.infer_expr(left, env, scope),
        };
        if let Some(edges) = boundary {
            self.classify_word(left, &left_ty, edges, line, env);
        }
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
        if let OrAction::Return(Some(arg)) | OrAction::Exit(Some(arg)) = action {
            self.infer_expr(arg, env, scope);
        }
        if let OrAction::Default(def) = action {
            let mut def_ty = self.infer_expr(def, env, scope);
            super::indexed::specialize(def, &mut def_ty, &base);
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
        env.present.clear();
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
        let outputs = super::sequences::Output::default();
        let inner_scope = EvalScope {
            yields: Some(&outputs),
            ..scope.with_cap(next_cap.as_ref())
        };
        self.check_block(body, &mut inner_env, inner_scope);
        outputs.finish().map_or(SoundTy::Void, |item| {
            SoundTy::List(Box::new(widen_list_elem_ty(item)))
        })
    }

    fn integer_operands(&mut self, operands: &[&SoundTy], line: usize) -> SoundTy {
        if operands
            .iter()
            .any(|ty| !matches!(ty, SoundTy::Int(..) | SoundTy::Unknown))
        {
            self.diags
                .push(prpl_diag::expressions::bit_type(self.file, line));
        }
        SoundTy::Int(None, None)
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
        let rt = if matches!(op, BinOp::And | BinOp::Or) {
            let branch = env.assuming(left, op == BinOp::And);
            let ty = self.infer_expr(right, &branch, scope);
            env.present.intersect(&branch.present);
            ty
        } else {
            self.infer_expr(right, env, scope)
        };
        if matches!(op, BinOp::Bit(_)) {
            return self.integer_operands(&[&lt, &rt], line);
        }
        if self.check_invalid_binary_operands(op, &lt, &rt, line) {
            return SoundTy::Unknown;
        }
        if let (SoundTy::Float(u1), SoundTy::Float(u2)) = (&lt, &rt) {
            return self.infer_float_unit_binary(op, u1, u2, line);
        }
        if op.is_arithmetic()
            && [&lt, &rt]
                .iter()
                .any(|ty| matches!(ty, SoundTy::Array(..) | SoundTy::List(_)))
        {
            return self.infer_array_broadcast_binary(op, (left, &lt), (right, &rt), line);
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

    fn infer_array_broadcast_binary(
        &mut self,
        op: BinOp,
        left: (&Expr, &SoundTy),
        right: (&Expr, &SoundTy),
        line: usize,
    ) -> SoundTy {
        let pair = match super::arrays::Broadcast::pair(left, right) {
            Ok(pair) => pair,
            Err(why) => {
                self.diags.push(prpl_diag::expressions::static_array_shape(
                    self.file, line, why,
                ));
                return SoundTy::Unknown;
            }
        };
        let (a, b) = (pair.left, pair.right);
        let elem = match (a, b) {
            (SoundTy::Float(u1), SoundTy::Float(u2)) => {
                self.infer_float_unit_binary(op, u1, u2, line)
            }
            (SoundTy::Int(..), SoundTy::Int(..)) => SoundTy::Int(None, None),
            (SoundTy::Float(u), SoundTy::Int(..)) if op == BinOp::Pow => SoundTy::Float(u.clone()),
            (SoundTy::Decimal, SoundTy::Decimal | SoundTy::Int(..))
            | (SoundTy::Int(..), SoundTy::Decimal)
                if op != BinOp::Rem =>
            {
                SoundTy::Decimal
            }
            (SoundTy::Text, SoundTy::Text) if op == BinOp::Add => SoundTy::Text,
            (SoundTy::Unknown | SoundTy::Generic(_), _)
            | (_, SoundTy::Unknown | SoundTy::Generic(_)) => return SoundTy::Unknown,
            _ => {
                self.diags.push(prpl_diag::expressions::array_operands(
                    self.file,
                    line,
                    &super::types::describe_sound_ty(a),
                    &super::types::describe_sound_ty(b),
                ));
                return SoundTy::Unknown;
            }
        };
        pair.result(elem)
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

pub(super) fn widen_list_elem_ty(ty: SoundTy) -> SoundTy {
    match ty {
        SoundTy::Int(_, _) => SoundTy::Int(None, None),
        // A named factory result carries the declared field bounds, even in a list.
        typed @ SoundTy::Record { name: Some(_), .. } => typed,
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
        SoundTy::Optional(inner) => match resolve_indexed_type(*inner, indices, has_slice) {
            ty @ (SoundTy::Optional(_) | SoundTy::Null) => ty,
            other => SoundTy::Optional(Box::new(other)),
        },
        SoundTy::Null => SoundTy::Null,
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
    op.is_comparison() || matches!(op, BinOp::And | BinOp::Or)
}
