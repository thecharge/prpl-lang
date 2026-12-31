//! Exact declaration constraints, dictionary lookups and store destinations.
use super::types::lower_sound_ty_ctx;
use super::{EvalScope, LocalBindings, SoundTy, SoundnessCtx, is_type_compatible};
use prpl_syntax::ast::{
    Expr, IndexItem, RecordFieldDecl, RecordFieldInit, StrPart, TextIndex, UnaryOp,
};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

type Fields = BTreeMap<String, SoundTy>;

fn is_int_literal(expr: &Expr) -> bool {
    matches!(expr, Expr::Int { .. })
        || matches!(
            expr,
            Expr::Unary {
                op: UnaryOp::Neg,
                expr,
                ..
            } if matches!(expr.as_ref(), Expr::Int { .. })
        )
}

// Only widen fields introduced by this literal. Named and spread records can
// carry bounds that are part of the type and must survive a mutable binding.
pub(super) fn mutable_type(expr: &Expr, mut ty: SoundTy) -> SoundTy {
    if matches!(ty, SoundTy::Int(_, _)) {
        return SoundTy::Int(None, None);
    }
    if let Expr::Call { callee, args, .. } = expr
        && matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "fill")
        && let [_, (false, fill_val)] = args.as_slice()
        && is_int_literal(fill_val)
        && let SoundTy::List(elem) = &mut ty
        && matches!(elem.as_ref(), SoundTy::Int(..))
    {
        **elem = SoundTy::Int(None, None);
    }
    if let (
        Expr::Record { fields: values, .. },
        SoundTy::Record {
            fields, name: None, ..
        },
    ) = (expr, &mut ty)
    {
        for field in values.iter().rev() {
            let RecordFieldInit::Field { name, value } = field else {
                break;
            };
            if let Some(t) = fields.get_mut(name)
                && (is_int_literal(value) || matches!(value, Expr::Record { .. }))
            {
                *t = mutable_type(value, std::mem::replace(t, SoundTy::Unknown));
            }
        }
    }
    ty
}

pub(super) fn shape(
    fields: &[RecordFieldDecl],
    index: Option<&TextIndex>,
    lower: impl Fn(&prpl_syntax::ast::TypeExpr) -> SoundTy,
) -> SoundTy {
    let types = fields
        .iter()
        .map(|f| (f.name.clone(), lower(&f.ty)))
        .collect();
    if index.is_none() && fields.iter().all(|f| f.projected.is_none()) {
        return SoundTy::Record {
            name: None,
            fields: types,
            nominal: false,
        };
    }
    SoundTy::Indexed {
        fields: types,
        optional: fields
            .iter()
            .filter(|f| f.optional)
            .map(|f| f.name.clone())
            .collect(),
        value: index.map(|i| Box::new(lower(&i.value))),
        projection: std::sync::Arc::new(super::Projection {
            all_readonly: index.is_some_and(|i| i.readonly),
            origins: fields
                .iter()
                .map(|f| (f.name.clone(), f.key_span))
                .collect(),
            readonly: fields
                .iter()
                .filter(|f| f.projected == Some(true))
                .map(|f| f.name.clone())
                .collect(),
        }),
    }
}

pub(super) fn spread(
    fields: &mut Fields,
    optional: &mut BTreeSet<String>,
    index: &mut Option<Box<SoundTy>>,
    spread: SoundTy,
) -> bool {
    let (source, missing) = match spread {
        SoundTy::Record { fields, .. } => (fields, BTreeSet::new()),
        SoundTy::Indexed {
            fields,
            optional,
            value,
            ..
        } => {
            if let Some(value) = value {
                *index = Some(match index.take() {
                    Some(prior) if prior != value => Box::new(SoundTy::Union(vec![*prior, *value])),
                    _ => value,
                });
            }
            (fields, optional)
        }
        _ => return false,
    };
    for (name, ty) in source {
        if missing.contains(&name) {
            if let Some(previous) = fields.get_mut(&name) {
                if !is_type_compatible(&ty, previous, false) {
                    *previous = SoundTy::Union(vec![previous.clone(), ty]);
                }
                continue;
            }
            optional.insert(name.clone());
        } else {
            optional.remove(&name);
        }
        fields.insert(name, ty);
    }
    true
}

pub(super) fn accepts(
    actual: &SoundTy,
    fields: &Fields,
    optional: &BTreeSet<String>,
    value: Option<&SoundTy>,
) -> bool {
    let source = match actual {
        SoundTy::Record { fields, .. } => fields,
        SoundTy::Indexed {
            fields: source,
            value: other,
            optional: missing,
            ..
        } => {
            if other
                .as_deref()
                .is_some_and(|v| value.is_none_or(|ty| !is_type_compatible(v, ty, false)))
                || missing
                    .iter()
                    .any(|k| fields.contains_key(k) && !optional.contains(k))
            {
                return false;
            }
            source
        }
        _ => return false,
    };
    fields.iter().all(|(key, ty)| {
        source.get(key).map_or_else(
            || optional.contains(key),
            |found| is_type_compatible(found, ty, false),
        )
    }) && source.iter().all(|(name, found)| match value {
        Some(ty) => is_type_compatible(found, ty, false),
        None => fields.contains_key(name),
    })
}

pub(super) fn union_property(parts: &[SoundTy], field: &str) -> Option<SoundTy> {
    let mut values = Vec::new();
    for member in parts {
        let ty = read(member, Some(field))?;
        if !values.contains(&ty) {
            values.push(ty);
        }
    }
    match values.len() {
        0 => None,
        1 => values.pop(),
        _ => Some(SoundTy::Union(values)),
    }
}

pub(super) fn text(expr: &Expr) -> Option<&str> {
    let Expr::Str { parts, .. } = expr else {
        return None;
    };
    match parts.as_slice() {
        [] => Some(""),
        [StrPart::Literal(s)] => Some(s),
        _ => None,
    }
}

fn exact(ty: &SoundTy) -> bool {
    match ty {
        SoundTy::TextValue(_) | SoundTy::BoolValue(_) => true,
        SoundTy::Union(options) => options.iter().any(exact),
        SoundTy::Optional(inner) => exact(inner),
        _ => false,
    }
}

// Only specialize a literal in a constrained context. Ordinary mutable text
// and Boolean bindings continue to accept other values of the same type.
pub(super) fn contextual<'a>(
    expr: &Expr,
    actual: &'a SoundTy,
    expected: &SoundTy,
) -> Cow<'a, SoundTy> {
    if !matches!(expr, Expr::Record { .. } | Expr::List { .. }) && !exact(expected) {
        return Cow::Borrowed(actual);
    }
    let mut result = actual.clone();
    specialize(expr, &mut result, expected);
    Cow::Owned(result)
}

// A nested literal can be narrowed only if both its shape and all leaves fit.
fn bounded_items(expr: &Expr, expected: &SoundTy) -> bool {
    match expr {
        Expr::List { items, .. } => {
            let SoundTy::List(elem) = expected else {
                return false;
            };
            items
                .iter()
                .all(|(spread, item)| !spread && bounded_items(item, elem))
        }
        Expr::Int { .. }
        | Expr::WideInt { .. }
        | Expr::Float { .. }
        | Expr::Decimal { .. }
        | Expr::Bool { .. }
        | Expr::Null { .. }
        | Expr::Str { .. }
        | Expr::Ident { .. }
        | Expr::Record { .. }
        | Expr::Unary { .. }
        | Expr::Binary { .. }
        | Expr::Ternary { .. }
        | Expr::Range { .. }
        | Expr::As { .. }
        | Expr::Is { .. }
        | Expr::Or { .. }
        | Expr::Pipe { .. }
        | Expr::Call { .. }
        | Expr::Field { .. }
        | Expr::Index { .. }
        | Expr::Lambda { .. }
        | Expr::For { .. } => {
            matches!(expected, SoundTy::Int(..)) && super::arrays::bounded_literal(expr, expected)
        }
    }
}

// Only a uniform record shape can be specialized from the common element
// type. Each literal still has to satisfy its own nested constraints.
fn record_items(expr: &Expr, found: &SoundTy, expected: &SoundTy) -> bool {
    let Expr::List { items, .. } = expr else {
        return false;
    };
    if !matches!(found, SoundTy::Record { .. })
        || !matches!(
            expected,
            SoundTy::Record { .. } | SoundTy::AppliedRecord(..)
        )
    {
        return false;
    }
    items.iter().all(|(spread, item)| {
        if *spread || !matches!(item, Expr::Record { .. }) {
            return false;
        }
        let mut candidate = found.clone();
        specialize(item, &mut candidate, expected);
        is_type_compatible(&candidate, expected, false)
    })
}

pub(super) fn specialize(expr: &Expr, actual: &mut SoundTy, expected: &SoundTy) {
    if let SoundTy::Optional(inner) = expected {
        return specialize(expr, actual, inner);
    }
    if let SoundTy::Union(members) = expected
        && matches!(expr, Expr::Record { .. })
    {
        for member in members {
            let mut candidate = actual.clone();
            specialize(expr, &mut candidate, member);
            if is_type_compatible(&candidate, member, false) {
                *actual = candidate;
                break;
            }
        }
        return;
    }
    // Ordinary inference widens a list of integer literals so subsequent
    // appends can change their values. An annotated list instead has a
    // known element range. Validate every literal against that range.
    if let (SoundTy::List(found), SoundTy::List(elem)) = (&mut *actual, expected)
        && (bounded_items(expr, expected) || record_items(expr, found, elem))
    {
        found.clone_from(elem);
        return;
    }
    if exact(expected) {
        specialize_scalar(expr, actual);
    }
    if let (
        Expr::Record { fields, .. },
        SoundTy::Record { fields: found, .. } | SoundTy::Indexed { fields: found, .. },
    ) = (expr, actual)
    {
        for entry in fields
            .iter()
            .rev()
            .take_while(|entry| !matches!(entry, RecordFieldInit::Spread(_)))
        {
            if let RecordFieldInit::Field { name, value } = entry
                && let Some(field) = found.get_mut(name)
                && let Some(constraint) = destination(expected, Some(name))
            {
                specialize(value, field, constraint);
            }
        }
    }
}

fn specialize_scalar(expr: &Expr, actual: &mut SoundTy) {
    if let Some(s) = text(expr) {
        *actual = SoundTy::TextValue(s.to_owned());
    } else if let Expr::Bool { value, .. } = expr {
        *actual = SoundTy::BoolValue(*value);
    }
}

fn destination<'a>(base: &'a SoundTy, key: Option<&str>) -> Option<&'a SoundTy> {
    match base {
        SoundTy::Record { fields, .. } => fields.get(key?),
        SoundTy::AppliedRecord(record, _) => destination(record, key),
        SoundTy::Indexed { fields, value, .. } => {
            key.and_then(|k| fields.get(k)).or(value.as_deref())
        }
        _ => None,
    }
}

pub(super) fn read(base: &SoundTy, key: Option<&str>) -> Option<SoundTy> {
    let ty = destination(base, key)?.clone();
    if let SoundTy::Indexed {
        fields, optional, ..
    } = base
        && key.is_none_or(|k| optional.contains(k) || !fields.contains_key(k))
        && !matches!(ty, SoundTy::Optional(_))
    {
        return Some(SoundTy::Optional(Box::new(ty)));
    }
    Some(ty)
}

impl SoundnessCtx<'_> {
    pub(super) fn check_map_access(
        &mut self,
        base: &SoundTy,
        key: Option<&str>,
        line: usize,
        store: bool,
    ) {
        let SoundTy::Indexed {
            fields,
            projection,
            value,
            ..
        } = base
        else {
            return;
        };
        let frozen = store && projection.frozen(key);
        if frozen || (value.is_none() && key.is_none_or(|k| !fields.contains_key(k))) {
            self.diags
                .push(prpl_diag::soundness::mapped_access(self.file, line, frozen));
        }
    }

    pub(super) fn check_index_fields(&mut self, fields: &[RecordFieldDecl], index: &TextIndex) {
        let params = BTreeSet::new();
        let lower = |ty| lower_sound_ty_ctx(ty, &self.enums, &self.records, &params);
        let expected = lower(&index.value);
        for field in fields {
            let actual = lower(&field.ty);
            if !is_type_compatible(&actual, &expected, false) {
                for (line, span) in [(field.key_line, field.key_span), (index.line, index.span)] {
                    self.diags.push(prpl_diag::soundness::index_conflict(
                        self.file,
                        line,
                        span,
                        &field.name,
                        &super::describe_sound_ty(&actual),
                        &super::describe_sound_ty(&expected),
                    ));
                }
            }
        }
    }

    pub(super) fn record_index(
        &mut self,
        base: &SoundTy,
        key: &Expr,
        env: &LocalBindings,
        scope: EvalScope<'_>,
        line: usize,
        store: bool,
    ) -> Option<SoundTy> {
        if !store && let SoundTy::Optional(inner) = base {
            return self
                .record_index(inner, key, env, scope, line, false)
                .map(|ty| match ty {
                    SoundTy::Optional(_) | SoundTy::Null => ty,
                    other => SoundTy::Optional(Box::new(other)),
                });
        }
        if !store && matches!(base, SoundTy::Null) {
            self.infer_expr(key, env, scope);
            return Some(SoundTy::Null);
        }
        if !matches!(
            base,
            SoundTy::Record { .. } | SoundTy::Indexed { .. } | SoundTy::AppliedRecord(..)
        ) {
            return None;
        }
        let ty = self.infer_expr(key, env, scope);
        if (store || matches!(base, SoundTy::Indexed { .. }))
            && !is_type_compatible(&ty, &SoundTy::Text, false)
        {
            self.diags
                .push(prpl_diag::soundness::text_index_required(self.file, line));
        }
        let name = match &ty {
            SoundTy::TextValue(s) => Some(s.as_str()),
            _ => text(key),
        };
        let found = if store {
            self.write_field(base, name, line)
        } else {
            self.check_map_access(base, name, line, false);
            read(base, name)
        };
        Some(found.unwrap_or(SoundTy::Unknown))
    }

    fn write_field(&mut self, base: &SoundTy, key: Option<&str>, line: usize) -> Option<SoundTy> {
        let found = destination(base, key).cloned();
        match base {
            SoundTy::Indexed { .. } => self.check_map_access(base, key, line, true),
            SoundTy::Record { .. } | SoundTy::AppliedRecord(..) if found.is_none() => {
                self.diags
                    .push(prpl_diag::soundness::mapped_access(self.file, line, false));
            }
            SoundTy::Record { .. } | SoundTy::AppliedRecord(..) | SoundTy::Unknown => {}
            _ => self
                .diags
                .push(prpl_diag::statements::invalid_assignment_target(
                    self.file, line,
                )),
        }
        found
    }

    fn store_base(&mut self, value: &Expr, env: &LocalBindings, scope: EvalScope<'_>) -> SoundTy {
        // Check the whole write path, including any readonly parent projection.
        self.store_type(value, env, scope)
            .unwrap_or_else(|| self.infer_expr(value, env, scope))
    }

    pub(super) fn store_type(
        &mut self,
        target: &Expr,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> Option<SoundTy> {
        match target {
            Expr::Index {
                value,
                indices,
                line,
            } => {
                let [IndexItem::Single(key)] = indices.as_slice() else {
                    return None;
                };
                let base = self.store_base(value, env, scope);
                if let SoundTy::List(elem) | SoundTy::Array(elem, _) = base {
                    if !matches!(
                        self.infer_expr(key, env, scope),
                        SoundTy::Int(..) | SoundTy::Unknown
                    ) {
                        self.diags
                            .push(prpl_diag::statements::invalid_assignment_target(
                                self.file, *line,
                            ));
                    }
                    return Some(*elem);
                }
                if !matches!(
                    base,
                    SoundTy::Record { .. }
                        | SoundTy::AppliedRecord(..)
                        | SoundTy::Indexed { .. }
                        | SoundTy::Unknown
                ) {
                    self.diags
                        .push(prpl_diag::statements::invalid_assignment_target(
                            self.file, *line,
                        ));
                }
                self.record_index(&base, key, env, scope, *line, true)
            }
            Expr::Field {
                value, field, line, ..
            } => {
                let base = self.store_base(value, env, scope);
                self.write_field(&base, Some(field), *line)
            }
            _ => None,
        }
    }
}

pub(super) enum ScalarProp {
    Valid(SoundTy),
    Unknown,
    NotScalar,
}

pub(super) fn scalar_property(ty: &SoundTy, field: &str) -> ScalarProp {
    let found = match ty {
        SoundTy::Int(_, _) => match field {
            "abs" | "sign" => Some(SoundTy::Int(None, None)),
            "is_even" | "is_odd" => Some(SoundTy::Bool),
            _ => None,
        },
        SoundTy::Float(unit) => match field {
            "abs" => Some(SoundTy::Float(unit.clone())),
            "floor" | "ceil" | "round" => Some(SoundTy::Int(None, None)),
            "is_finite" | "is_nan" => Some(SoundTy::Bool),
            _ => None,
        },
        SoundTy::Text | SoundTy::TextValue(_) => match field {
            "len" | "byte_len" => Some(SoundTy::Int(None, None)),
            "is_empty" => Some(SoundTy::Bool),
            "chars" | "lines" => Some(SoundTy::List(Box::new(SoundTy::Text))),
            _ => None,
        },
        SoundTy::Bool | SoundTy::BoolValue(_) | SoundTy::Decimal | SoundTy::Void => None,
        _ => return ScalarProp::NotScalar,
    };
    found.map_or(ScalarProp::Unknown, ScalarProp::Valid)
}
