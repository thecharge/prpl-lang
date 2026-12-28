use super::{OverloadCandidate, OverloadSpecificity, SoundRecordDef, SoundTy};
use crate::units::{ArrayShape, ShapeDim, UnitDim};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{LimitBound, TypeArg, TypeExpr};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Check sound type compatibility:
/// - Opaque `Data` NEVER coerces silently to concrete types (`E005`).
/// - Immutable reads allow covariant refinement & structural width subtyping.
/// - `is_mut == true` and mutable containers (`Ring`, `Board`, `Map`, `Set`, `Buf`) are strictly invariant (`E005`).
pub fn is_type_compatible(actual: &SoundTy, expected: &SoundTy, is_mut: bool) -> bool {
    if matches!(actual, SoundTy::Unknown | SoundTy::Any)
        || matches!(
            expected,
            SoundTy::Unknown | SoundTy::Any | SoundTy::Generic(_)
        )
    {
        return true;
    }
    if !is_mut {
        if let SoundTy::Union(options) = actual {
            return options
                .iter()
                .all(|t| is_type_compatible(t, expected, false));
        }
        if let SoundTy::Union(options) = expected {
            return options.iter().any(|t| is_type_compatible(actual, t, false));
        }
    }
    // Opaque Data cannot coerce to anything except Data without `as T`.
    if matches!(actual, SoundTy::Data) {
        return matches!(expected, SoundTy::Data);
    }
    if matches!(actual, SoundTy::Null) {
        return matches!(expected, SoundTy::Optional(_) | SoundTy::Null);
    }
    if is_mut {
        return is_mut_type_compatible(actual, expected);
    }
    is_immut_type_compatible(actual, expected)
}

fn is_mut_type_compatible(actual: &SoundTy, expected: &SoundTy) -> bool {
    if let (SoundTy::List(a), SoundTy::List(e)) = (actual, expected)
        && (matches!(a.as_ref(), SoundTy::Unknown | SoundTy::Any)
            || matches!(e.as_ref(), SoundTy::Any))
    {
        return true;
    }
    actual == expected
}

fn is_immut_type_compatible(actual: &SoundTy, expected: &SoundTy) -> bool {
    match (actual, expected) {
        (SoundTy::Callback(a, result), SoundTy::Callback(e, required)) => {
            // The caller supplies the declared inputs. It receives the actual result.
            a.len() == e.len()
                && a.iter()
                    .zip(e)
                    .all(|(param, supplied)| is_type_compatible(supplied, param, false))
                && is_type_compatible(result, required, false)
        }
        (SoundTy::TextValue(_), SoundTy::Text) | (SoundTy::BoolValue(_), SoundTy::Bool) => true,
        (
            _,
            SoundTy::Indexed {
                fields,
                optional,
                value,
                ..
            },
        ) => super::indexed::accepts(actual, fields, optional, value.as_deref()),
        _ => compatible_shapes(actual, expected),
    }
}

fn compatible_shapes(actual: &SoundTy, expected: &SoundTy) -> bool {
    match (actual, expected) {
        (SoundTy::AppliedRecord(a, aa), SoundTy::AppliedRecord(e, ea)) => {
            applied_records_compatible(a, aa, e, ea)
        }
        (SoundTy::Record { name: None, .. }, SoundTy::AppliedRecord(record, _)) => {
            is_type_compatible(actual, record, false)
        }
        (SoundTy::AppliedRecord(record, _), SoundTy::Record { name: None, .. }) => {
            is_type_compatible(record, expected, false)
        }
        (SoundTy::Int(alo, ahi), SoundTy::Int(elo, ehi)) => {
            int_bounds_compatible((*alo, *ahi), (*elo, *ehi))
        }
        (SoundTy::Float(u1), SoundTy::Float(u2)) => u1 == u2,
        (SoundTy::Optional(a), SoundTy::Optional(b)) => is_type_compatible(a, b, false),
        (a, SoundTy::Optional(inner)) => is_type_compatible(a, inner, false),
        (SoundTy::List(a), SoundTy::List(e) | SoundTy::Array(e, _)) => {
            is_type_compatible(a, e, false)
        }
        (SoundTy::Array(a, sa), SoundTy::Array(e, se)) => {
            is_type_compatible(a, e, false) && sa == se
        }
        (SoundTy::MutContainer(k1, t1), SoundTy::MutContainer(k2, t2)) => {
            // Mutable containers are strictly invariant in T!
            k1 == k2 && t1 == t2
        }
        (
            SoundTy::Record {
                name: an,
                fields: af,
                nominal: anom,
            },
            SoundTy::Record {
                name: en,
                fields: ef,
                nominal: enom,
            },
        ) => records_compatible((an, af, *anom), (en, ef, *enom)),
        (a, b) => a == b,
    }
}

fn applied_records_compatible(a: &SoundTy, aa: &[SoundTy], e: &SoundTy, ea: &[SoundTy]) -> bool {
    aa.len() == ea.len()
        && aa
            .iter()
            .zip(ea.iter())
            .all(|(a, e)| is_type_compatible(a, e, false))
        && matches!((a, e), (SoundTy::Record {name: Some(x), ..}, SoundTy::Record {name: Some(y), ..}) if x == y)
}

fn int_bounds_compatible(
    (alo, ahi): (Option<i64>, Option<i64>),
    (elo, ehi): (Option<i64>, Option<i64>),
) -> bool {
    let lo_ok = match (alo, elo) {
        (_, None) => true,
        (Some(a), Some(e)) => a >= e,
        (None, Some(_)) => false,
    };
    let hi_ok = match (ahi, ehi) {
        (_, None) => true,
        (Some(a), Some(e)) => a <= e,
        (None, Some(_)) => false,
    };
    lo_ok && hi_ok
}

fn records_compatible(
    (an, af, anom): (&Option<String>, &BTreeMap<String, SoundTy>, bool),
    (en, ef, enom): (&Option<String>, &BTreeMap<String, SoundTy>, bool),
) -> bool {
    if (anom || enom) && an.is_some() && en.is_some() && an != en {
        return false;
    }
    // Covariant structural width subtyping for immutable records.
    ef.iter().all(|(k, et)| {
        af.get(k)
            .is_some_and(|at| is_type_compatible(at, et, false))
    })
}

/// Resolve an overloaded call by order-independent most-specific match (`S-FN-5`, `S-PKG-1`, `E054`).
pub fn resolve_overload<'a>(
    candidates: &'a [OverloadCandidate],
    arg_ty: &SoundTy,
    file: &str,
    line: usize,
) -> Result<&'a OverloadCandidate, Box<Diagnostic>> {
    let mut ranked: Vec<(OverloadSpecificity, usize, &'a OverloadCandidate)> = Vec::new();
    for cand in candidates {
        if let Some((spec, field_count)) = match_specificity(arg_ty, &cand.first_param) {
            ranked.push((spec, field_count, cand));
        }
    }
    if ranked.is_empty() {
        return Err(Box::new(prpl_diag::soundness::no_overload(file, line)));
    }
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    if ranked.len() >= 2 && ranked[0].0 == ranked[1].0 && ranked[0].1 == ranked[1].1 {
        return Err(Box::new(prpl_diag::soundness::ambiguous_overload(
            file,
            line,
            &ranked[0].2.name,
        )));
    }
    Ok(ranked[0].2)
}

fn match_specificity(actual: &SoundTy, param: &SoundTy) -> Option<(OverloadSpecificity, usize)> {
    if matches!(param, SoundTy::Generic(_)) {
        return Some((OverloadSpecificity::Generic, 0));
    }
    if actual == param {
        return Some((OverloadSpecificity::Exact, usize::MAX));
    }
    if let (
        SoundTy::Record {
            fields: af,
            nominal: false,
            ..
        },
        SoundTy::Record {
            fields: pf,
            nominal: false,
            ..
        },
    ) = (actual, param)
        && is_type_compatible(actual, param, false)
    {
        return Some((OverloadSpecificity::StructuralSuper, pf.len().min(af.len())));
    }
    None
}

pub use prpl_diag::soundness::generic_instantiation_error;

pub(super) fn lower_sound_ty_ctx(
    te: &TypeExpr,
    enums: &BTreeMap<String, BTreeSet<String>>,
    records: &BTreeMap<String, SoundRecordDef>,
    tparams: &BTreeSet<String>,
) -> SoundTy {
    use prpl_syntax::ast::LiteralType;
    match te {
        TypeExpr::Literal(LiteralType::Text(s), _) => SoundTy::TextValue(s.clone()),
        TypeExpr::Literal(LiteralType::Bool(b), _) => SoundTy::BoolValue(*b),
        TypeExpr::Literal(LiteralType::Int(i), _) => SoundTy::Int(Some(*i), Some(*i)),
        TypeExpr::Indexed { fields, index } => super::indexed::shape(fields, Some(index), |ty| {
            lower_sound_ty_ctx(ty, enums, records, tparams)
        }),
        TypeExpr::Limits { base, lo, hi, .. } => {
            lower_limits_ty(base, lo.as_ref(), hi.as_ref(), enums, records, tparams)
        }
        TypeExpr::Union(parts) => SoundTy::Union(
            parts
                .iter()
                .map(|t| lower_sound_ty_ctx(t, enums, records, tparams))
                .collect(),
        ),
        TypeExpr::Optional(inner) => {
            SoundTy::Optional(Box::new(lower_sound_ty_ctx(inner, enums, records, tparams)))
        }
        TypeExpr::List(inner) => {
            SoundTy::List(Box::new(lower_sound_ty_ctx(inner, enums, records, tparams)))
        }
        TypeExpr::Array { elem, dims } => {
            let sdims = dims
                .iter()
                .map(|d| match d {
                    prpl_syntax::ast::ArrayDim::Fixed(n) => ShapeDim::Fixed(*n),
                    prpl_syntax::ast::ArrayDim::Named(s) => ShapeDim::Named(s.clone()),
                })
                .collect();
            SoundTy::Array(
                Box::new(lower_sound_ty_ctx(elem, enums, records, tparams)),
                ArrayShape { dims: sdims },
            )
        }
        TypeExpr::Record(fields) => super::indexed::shape(fields, None, |ty| {
            lower_sound_ty_ctx(ty, enums, records, tparams)
        }),
        TypeExpr::Named { path, args } => lower_named_ty(path, args, enums, records, tparams),
        TypeExpr::Fn { params, ret } => {
            let lower = |ty: &TypeExpr| lower_sound_ty_ctx(ty, enums, records, tparams);
            let result = ret.as_ref().map_or(SoundTy::Void, |r| {
                let ok = lower(&r.ok_ty);
                match &r.err_ty {
                    Some(err) => SoundTy::Result(Box::new(ok), type_expr_short_name(err)),
                    None => ok,
                }
            });
            SoundTy::Callback(params.iter().map(lower).collect(), Box::new(result))
        }
        _ => SoundTy::Unknown,
    }
}

fn lower_limits_ty(
    base: &TypeExpr,
    lo: Option<&LimitBound>,
    hi: Option<&LimitBound>,
    enums: &BTreeMap<String, BTreeSet<String>>,
    records: &BTreeMap<String, SoundRecordDef>,
    tparams: &BTreeSet<String>,
) -> SoundTy {
    let lowered = lower_sound_ty_ctx(base, enums, records, tparams);
    if matches!(lowered, SoundTy::Int(_, _)) {
        let lo_v = match lo {
            Some(LimitBound::Int(v)) => Some(*v),
            _ => None,
        };
        let hi_v = match hi {
            Some(LimitBound::Int(v)) => Some(*v),
            _ => None,
        };
        SoundTy::Int(lo_v, hi_v)
    } else {
        lowered
    }
}

fn lower_named_ty(
    path: &[String],
    args: &[TypeArg],
    enums: &BTreeMap<String, BTreeSet<String>>,
    records: &BTreeMap<String, SoundRecordDef>,
    tparams: &BTreeSet<String>,
) -> SoundTy {
    let name = path.last().map_or("", String::as_str);
    if tparams.contains(name) {
        return SoundTy::Generic(name.to_owned());
    }
    if matches!(name, "Ring" | "Board" | "Map" | "Set" | "Buf")
        && let Some(TypeArg::Type(t)) = args.first()
    {
        return SoundTy::MutContainer(
            name.to_owned(),
            Box::new(lower_sound_ty_ctx(t, enums, records, tparams)),
        );
    }
    if name == "list"
        && let Some(TypeArg::Type(t)) = args.first()
    {
        let inner = lower_sound_ty_ctx(t, enums, records, tparams);
        if inner == SoundTy::Any {
            return SoundTy::List(Box::new(SoundTy::Any));
        }
    }
    if matches!(name, "float" | "f64" | "f32" | "f16" | "bf16" | "f128") {
        let dim = args
            .first()
            .and_then(|a| match a {
                TypeArg::Unit(u) => UnitDim::parse(u).ok(),
                _ => None,
            })
            .unwrap_or_default();
        return SoundTy::Float(dim);
    }
    if let Some(rec) = records.get(name) {
        return instantiate_record(name, rec, args, |t| {
            lower_sound_ty_ctx(t, enums, records, tparams)
        });
    }
    named_scalar_ty(name, enums)
}

fn instantiate_record(
    name: &str,
    rec: &SoundRecordDef,
    args: &[TypeArg],
    resolve: impl Fn(&TypeExpr) -> SoundTy,
) -> SoundTy {
    if let Some(alias) = &rec.alias {
        return alias.clone();
    }
    if let Some(params) = &rec.type_params
        && !params.is_empty()
    {
        let actual: Vec<_> = args
            .iter()
            .map(|arg| match arg {
                TypeArg::Type(t) => resolve(t),
                _ => SoundTy::Unknown,
            })
            .collect();
        let subst = params.iter().cloned().zip(actual.iter().cloned()).collect();
        let record = SoundTy::Record {
            name: Some(name.to_owned()),
            fields: rec.fields.clone(),
            nominal: true,
        };
        return SoundTy::AppliedRecord(
            Arc::new(substitute_sound_ty(&record, &subst)),
            actual.into(),
        );
    }
    let record = SoundTy::Record {
        name: Some(name.to_owned()),
        fields: rec.fields.clone(),
        nominal: rec.nominal || rec.type_params.is_none(),
    };
    if rec.type_params.is_none() {
        let values = args
            .iter()
            .map(|arg| match arg {
                TypeArg::Type(t) => resolve(t),
                TypeArg::Int(n) => SoundTy::StaticValue(n.to_string()),
                TypeArg::Float(f) => SoundTy::StaticValue(format!("{f:?}")),
                TypeArg::Text(s) => SoundTy::StaticValue(format!("{s:?}")),
                TypeArg::Unit(s) => SoundTy::StaticValue(s.clone()),
            })
            .collect();
        return SoundTy::AppliedRecord(Arc::new(record), values);
    }
    record
}

pub(super) fn type_expr_short_name(te: &TypeExpr) -> String {
    match te {
        TypeExpr::Named { path, .. } => path.join("."),
        other => format!("{other:?}"),
    }
}

pub(super) fn check_record_literal_compat(
    actual: &SoundTy,
    expected: &SoundTy,
    records: &BTreeMap<String, SoundRecordDef>,
) -> bool {
    if let SoundTy::AppliedRecord(record, _) = expected {
        return check_record_literal_compat(actual, record, records);
    }
    if let (SoundTy::List(a), SoundTy::List(e)) | (SoundTy::Optional(a), SoundTy::Optional(e)) =
        (actual, expected)
    {
        return check_record_literal_compat(a, e, records);
    }
    let (
        SoundTy::Record {
            name: None,
            fields: af,
            ..
        },
        SoundTy::Record {
            name: Some(en),
            fields: ef,
            ..
        },
    ) = (actual, expected)
    else {
        return false;
    };
    let base_name = en.split('<').next().unwrap_or(en);
    let defaults = records.get(base_name).map(|r| &r.defaults);
    ef.iter().all(|(k, et)| {
        if let Some(at) = af.get(k) {
            is_type_compatible(at, et, false)
                || matches!((at, et), (SoundTy::Int(None, None), SoundTy::Int(_, _)))
        } else {
            defaults.is_some_and(|d| d.contains(k))
        }
    })
}

fn format_shape_dims(shape: &crate::units::ArrayShape) -> String {
    shape
        .dims
        .iter()
        .map(|d| match d {
            crate::units::ShapeDim::Fixed(n) => n.to_string(),
            crate::units::ShapeDim::Named(name) => name.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_record_shape(name: Option<&str>, fields: &BTreeMap<String, SoundTy>) -> String {
    if let Some(n) = name {
        return n.to_owned();
    }
    if fields.is_empty() {
        return prpl_constants::types::RECORD.to_owned();
    }
    let body = fields
        .iter()
        .map(|(k, v)| format!("{k}: {}", describe_sound_ty(v)))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{{ {body} }}")
}

fn describe_integer(lo: Option<i64>, hi: Option<i64>) -> String {
    match (lo, hi) {
        (Some(lo), Some(hi)) => format!("int({lo}, {hi})"),
        (Some(lo), None) => format!("int({lo}, _)"),
        (None, Some(hi)) => format!("int(_, {hi})"),
        (None, None) => prpl_constants::types::INT.to_owned(),
    }
}

/// Render a checked type using PRPL notation for diagnostics and editor hints.
pub fn describe_sound_ty(ty: &SoundTy) -> String {
    match ty {
        SoundTy::TextValue(_) | SoundTy::BoolValue(_) | SoundTy::Indexed { .. } => {
            describe_constraint(ty)
        }
        SoundTy::Int(lo, hi) => describe_integer(*lo, *hi),
        SoundTy::Float(u) if !u.is_dimensionless() => format!("float<{}>", u.format_canonical()),
        SoundTy::UInt64
        | SoundTy::Float(_)
        | SoundTy::Decimal
        | SoundTy::Text
        | SoundTy::Bool
        | SoundTy::Void
        | SoundTy::Null
        | SoundTy::Data
        | SoundTy::Any
        | SoundTy::Unknown => scalar_name(ty).expect("scalar type").to_owned(),
        SoundTy::Union(parts) => parts
            .iter()
            .map(describe_sound_ty)
            .collect::<Vec<_>>()
            .join(" | "),
        SoundTy::List(inner) => format!("{}[]", describe_sound_ty(inner)),
        SoundTy::Array(inner, shape) => {
            format!("{}[{}]", describe_sound_ty(inner), format_shape_dims(shape))
        }
        SoundTy::Optional(inner) => format!("{}?", describe_sound_ty(inner)),
        SoundTy::Result(ok, err) => format!("{} or {err}", describe_sound_ty(ok)),
        SoundTy::Callback(params, ret) => format!(
            "fn({}): {}",
            params
                .iter()
                .map(describe_sound_ty)
                .collect::<Vec<_>>()
                .join(", "),
            describe_sound_ty(ret)
        ),
        SoundTy::Record { name, fields, .. } => format_record_shape(name.as_deref(), fields),
        SoundTy::AppliedRecord(record, args) => format!(
            "{}<{}>",
            describe_sound_ty(record),
            args.iter()
                .map(describe_sound_ty)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        SoundTy::Enum(name) | SoundTy::Generic(name) | SoundTy::StaticValue(name) => name.clone(),
        SoundTy::MutContainer(kind, inner) => format!("{kind}<{}>", describe_sound_ty(inner)),
    }
}

fn describe_constraint(ty: &SoundTy) -> String {
    match ty {
        SoundTy::TextValue(s) => format!("`{}`", s.replace('`', "\\`")),
        SoundTy::BoolValue(b) => b.to_string(),
        SoundTy::Indexed {
            fields,
            optional,
            value,
            projection,
        } => {
            let mut parts = Vec::new();
            if let Some(value) = value {
                parts.push(format!("[k: text]: {}", describe_sound_ty(value)));
            }
            for (name, ty) in fields {
                let marker = if optional.contains(name) { "?" } else { "" };
                let prefix = if projection.frozen(Some(name)) {
                    "readonly "
                } else {
                    ""
                };
                parts.push(format!("{prefix}{name}{marker}: {}", describe_sound_ty(ty)));
            }
            format!("{{ {} }}", parts.join(", "))
        }
        _ => unreachable!("expected a literal or index constraint"),
    }
}

fn scalar_name(ty: &SoundTy) -> Option<&'static str> {
    use prpl_constants::types;
    match ty {
        SoundTy::Int(_, _) => Some(types::INT),
        SoundTy::UInt64 => Some(types::UINT64),
        SoundTy::Float(_) => Some(types::FLOAT),
        SoundTy::Decimal => Some("decimal"),
        SoundTy::Text => Some(types::TEXT),
        SoundTy::Bool => Some(types::BOOL),
        SoundTy::Void => Some(types::VOID),
        SoundTy::Null => Some(types::NULL),
        SoundTy::Data => Some(types::DATA),
        SoundTy::Any => Some("any"),
        SoundTy::Unknown => Some(types::UNKNOWN),
        _ => None,
    }
}

pub(super) fn classify_type_mismatch(
    actual: &SoundTy,
    expected: &SoundTy,
    ctx: &str,
) -> (&'static str, String) {
    match (actual, expected) {
        (SoundTy::Float(au), SoundTy::Float(eu)) if au != eu => (
            "E012",
            format!(
                "unit mismatch in {ctx}: expected `{}`, got `{}`",
                eu.format_canonical(),
                au.format_canonical()
            ),
        ),
        (SoundTy::Int(_, _), SoundTy::Float(_)) | (SoundTy::Float(_), SoundTy::Int(_, _)) => (
            "E009",
            format!(
                "numeric type mismatch in {ctx}: expected `{}`, got `{}`",
                describe_sound_ty(expected),
                describe_sound_ty(actual)
            ),
        ),
        _ => (
            "E005",
            format!(
                "type mismatch in {ctx}: expected `{}`, got `{}`",
                describe_sound_ty(expected),
                describe_sound_ty(actual)
            ),
        ),
    }
}

pub(super) fn std_module_has_member(module: &str, member: &str) -> bool {
    let members = prpl_stdlib::std_module_members(module);
    if !members.is_empty() {
        return members.iter().any(|m| m.name == member);
    }
    match module {
        "pool" => matches!(member, "new" | "alloc" | "free" | "Pool"),
        _ => true,
    }
}

pub(super) fn unify_generic(param: &SoundTy, arg: &SoundTy, subst: &mut BTreeMap<String, SoundTy>) {
    if matches!(arg, SoundTy::Unknown) {
        return;
    }
    match (param, arg) {
        (SoundTy::Callback(ps, pr), SoundTy::Callback(args, ret)) => {
            for (p, a) in ps.iter().zip(args) {
                unify_generic(p, a, subst);
            }
            unify_generic(pr, ret, subst);
        }
        (SoundTy::AppliedRecord(record, params), arg) => {
            if let SoundTy::AppliedRecord(_, args) = arg {
                for (p, a) in params.iter().zip(args.iter()) {
                    unify_generic(p, a, subst);
                }
            } else if let (
                SoundTy::Record { fields, .. },
                SoundTy::Record {
                    fields: actual,
                    name: None,
                    ..
                },
            ) = (record.as_ref(), arg)
            {
                for (k, v) in fields {
                    if let Some(a) = actual.get(k) {
                        unify_generic(v, a, subst);
                    }
                }
            }
        }
        (SoundTy::Generic(tp), _) => {
            if let Some(prev) = subst.get_mut(tp) {
                *prev = widen_generic_arg(prev, arg);
            } else {
                subst.insert(tp.clone(), arg.clone());
            }
        }
        (SoundTy::List(p), SoundTy::List(a))
        | (SoundTy::Array(p, _), SoundTy::Array(a, _))
        | (SoundTy::MutContainer(_, p), SoundTy::MutContainer(_, a))
        | (SoundTy::Optional(p), SoundTy::Optional(a)) => unify_generic(p, a, subst),
        (SoundTy::Optional(p), a) => unify_generic(p, a, subst),
        _ => {}
    }
}

pub(super) fn substitute_sound_ty(ty: &SoundTy, subst: &BTreeMap<String, SoundTy>) -> SoundTy {
    if subst.is_empty() {
        return ty.clone();
    }
    match ty {
        SoundTy::Record {
            name,
            fields,
            nominal,
        } => SoundTy::Record {
            name: name.clone(),
            nominal: *nominal,
            fields: fields
                .iter()
                .map(|(k, v)| (k.clone(), substitute_sound_ty(v, subst)))
                .collect(),
        },
        SoundTy::AppliedRecord(record, args) => SoundTy::AppliedRecord(
            Arc::new(substitute_sound_ty(record, subst)),
            args.iter()
                .map(|arg| substitute_sound_ty(arg, subst))
                .collect(),
        ),
        SoundTy::Union(parts) => SoundTy::Union(
            parts
                .iter()
                .map(|t| substitute_sound_ty(t, subst))
                .collect(),
        ),
        SoundTy::Generic(tp) => subst.get(tp).cloned().unwrap_or_else(|| ty.clone()),
        SoundTy::List(inner) => SoundTy::List(Box::new(substitute_sound_ty(inner, subst))),
        SoundTy::Optional(inner) => SoundTy::Optional(Box::new(substitute_sound_ty(inner, subst))),
        SoundTy::Array(inner, shape) => {
            SoundTy::Array(Box::new(substitute_sound_ty(inner, subst)), shape.clone())
        }
        SoundTy::Result(ok, err) => {
            SoundTy::Result(Box::new(substitute_sound_ty(ok, subst)), err.clone())
        }
        SoundTy::Callback(params, ret) => SoundTy::Callback(
            params
                .iter()
                .map(|p| substitute_sound_ty(p, subst))
                .collect(),
            Box::new(substitute_sound_ty(ret, subst)),
        ),
        SoundTy::MutContainer(k, inner) => {
            SoundTy::MutContainer(k.clone(), Box::new(substitute_sound_ty(inner, subst)))
        }
        other => other.clone(),
    }
}

fn named_int_ty(name: &str) -> Option<SoundTy> {
    use prpl_constants::types;
    match name {
        types::I8 => Some(SoundTy::Int(
            Some(i64::from(i8::MIN)),
            Some(i64::from(i8::MAX)),
        )),
        types::I16 => Some(SoundTy::Int(
            Some(i64::from(i16::MIN)),
            Some(i64::from(i16::MAX)),
        )),
        types::I32 => Some(SoundTy::Int(
            Some(i64::from(i32::MIN)),
            Some(i64::from(i32::MAX)),
        )),
        types::U8 => Some(SoundTy::Int(Some(0), Some(i64::from(u8::MAX)))),
        types::U16 => Some(SoundTy::Int(Some(0), Some(i64::from(u16::MAX)))),
        types::U32 => Some(SoundTy::Int(Some(0), Some(i64::from(u32::MAX)))),
        types::INT
        | types::I64
        | types::I128
        | types::I256
        | types::I512
        | types::U64
        | types::U128
        | types::U256
        | types::U512
        | types::ISIZE
        | types::USIZE => Some(SoundTy::Int(None, None)),
        types::UINT64 => Some(SoundTy::UInt64),
        _ => None,
    }
}

pub(super) fn named_scalar_ty(name: &str, enums: &BTreeMap<String, BTreeSet<String>>) -> SoundTy {
    use prpl_constants::types;
    if let Some(ty) = named_int_ty(name) {
        return ty;
    }
    match name {
        types::FLOAT | types::F16 | types::BF16 | types::F32 | types::F64 | types::F128 => {
            SoundTy::Float(UnitDim::default())
        }
        "decimal" | "Decimal" => SoundTy::Decimal,
        types::TEXT
        | types::CHAR
        | types::EMAIL
        | types::E164
        | types::COUNTRY_CODE
        | types::LANGUAGE_TAG
        | types::CURRENCY
        | types::IBAN
        | types::BIC
        | types::UUID
        | types::ULID
        | types::URL
        | types::IP_ADDR
        | types::CIDR
        | types::MAC_ADDR
        | types::HOSTNAME
        | types::SEMVER
        | types::MIME_TYPE => SoundTy::Text,
        types::BOOL => SoundTy::Bool,
        types::VOID => SoundTy::Void,
        types::NULL => SoundTy::Null,
        types::DATA => SoundTy::Data,
        "any" => SoundTy::Any,
        other if enums.contains_key(other) => SoundTy::Enum(other.to_owned()),
        _ => SoundTy::Unknown,
    }
}

fn widen_generic_arg(prev: &SoundTy, next: &SoundTy) -> SoundTy {
    match (prev, next) {
        (SoundTy::Int(l1, h1), SoundTy::Int(l2, h2)) => SoundTy::Int(
            l1.zip(*l2).map(|(a, b)| a.min(b)),
            h1.zip(*h2).map(|(a, b)| a.max(b)),
        ),
        (SoundTy::TextValue(_), SoundTy::Text | SoundTy::TextValue(_))
        | (SoundTy::Text, SoundTy::TextValue(_)) => SoundTy::Text,
        (SoundTy::BoolValue(_), SoundTy::Bool | SoundTy::BoolValue(_))
        | (SoundTy::Bool, SoundTy::BoolValue(_)) => SoundTy::Bool,
        _ => prev.clone(),
    }
}

#[test]
fn decimal_aliases_round_trip_to_the_same_scalar_name() {
    for name in ["decimal", "Decimal"] {
        let ty = named_scalar_ty(name, &BTreeMap::new());
        assert!(matches!(ty, SoundTy::Decimal));
        assert_eq!(scalar_name(&ty), Some("decimal"));
    }
}
