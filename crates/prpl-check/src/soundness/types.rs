use super::{OverloadCandidate, OverloadSpecificity, SoundRecordDef, SoundTy};
use crate::units::{ArrayShape, ShapeDim, UnitDim};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Expr, LimitBound, TypeArg, TypeExpr};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Check sound type compatibility:
/// - Opaque `Data` NEVER coerces silently to concrete types (`E005`).
/// - Immutable reads allow covariant refinement & structural width subtyping.
/// - `is_mut == true` and mutable containers (`Ring`, `Board`, `Map`, `Set`, `Buf`) are strictly invariant (`E005`).
pub fn is_type_compatible(actual: &SoundTy, expected: &SoundTy, is_mut: bool) -> bool {
    if matches!(actual, SoundTy::Unknown)
        || matches!(expected, SoundTy::Unknown | SoundTy::Generic(_))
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
    if let (SoundTy::List(a), SoundTy::List(_)) = (actual, expected)
        && matches!(a.as_ref(), SoundTy::Unknown)
    {
        return true;
    }
    actual == expected
}

fn is_immut_type_compatible(actual: &SoundTy, expected: &SoundTy) -> bool {
    match (actual, expected) {
        (SoundTy::AppliedRecord(a, aa), SoundTy::AppliedRecord(e, ea)) => {
            aa.len() == ea.len()
                && aa
                    .iter()
                    .zip(ea.iter())
                    .all(|(a, e)| is_type_compatible(a, e, false))
                && matches!((a.as_ref(), e.as_ref()), (SoundTy::Record {name: Some(x), ..}, SoundTy::Record {name: Some(y), ..}) if x == y)
        }
        (SoundTy::Record { name: None, .. }, SoundTy::AppliedRecord(record, _))
        | (SoundTy::AppliedRecord(record, _), SoundTy::Record { name: None, .. }) => match actual {
            SoundTy::AppliedRecord(..) => is_type_compatible(record, expected, false),
            _ => is_type_compatible(actual, record, false),
        },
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
        return Err(Box::new(Diagnostic::error(
            "E005",
            file,
            line,
            "no matching function overload for argument type",
            "None of the declared overloads accept this argument type.",
            "Pass a value matching one of the declared overload signatures.",
        )));
    }
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    if ranked.len() >= 2 && ranked[0].0 == ranked[1].0 && ranked[0].1 == ranked[1].1 {
        return Err(Box::new(Diagnostic::error(
            "E054",
            file,
            line,
            format!("ambiguous overload call to '{}'", ranked[0].2.name),
            "Two overloads match this call equally specifically regardless of file order.",
            "Add a more specific overload or narrow the argument type.",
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

/// Format a generic instantiation call-stack diagnostic (`S-TYP-14..16`).
pub fn generic_instantiation_error(
    code: &str,
    file: &str,
    line: usize,
    msg: &str,
    call_stack: &[(String, String, usize)],
    fix: &str,
) -> Diagnostic {
    let trace = call_stack
        .iter()
        .map(|(fn_inst, f, l)| format!("in {fn_inst} called at {f}:{l}"))
        .collect::<Vec<_>>()
        .join("; ");
    Diagnostic::error(code, file, line, msg, trace, fix)
}

pub(super) fn lower_sound_ty_ctx(
    te: &TypeExpr,
    enums: &BTreeMap<String, BTreeSet<String>>,
    records: &BTreeMap<String, SoundRecordDef>,
    tparams: &BTreeSet<String>,
) -> SoundTy {
    match te {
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
        TypeExpr::Record(fields) => {
            let map = fields
                .iter()
                .map(|f| {
                    (
                        f.name.clone(),
                        lower_sound_ty_ctx(&f.ty, enums, records, tparams),
                    )
                })
                .collect();
            SoundTy::Record {
                name: None,
                fields: map,
                nominal: false,
            }
        }
        TypeExpr::Named { path, args } => lower_named_ty(path, args, enums, records, tparams),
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
    if matches!(name, "float" | "f64" | "f32" | "f16" | "bf16") {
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
        if let Some(alias) = &rec.alias {
            return alias.clone();
        }
        if let Some(params) = &rec.type_params
            && !params.is_empty()
        {
            let actual: Vec<_> = args
                .iter()
                .map(|arg| match arg {
                    TypeArg::Type(t) => lower_sound_ty_ctx(t, enums, records, tparams),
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
                    TypeArg::Type(t) => lower_sound_ty_ctx(t, enums, records, tparams),
                    TypeArg::Int(n) => SoundTy::StaticValue(n.to_string()),
                    TypeArg::Float(f) => SoundTy::StaticValue(format!("{f:?}")),
                    TypeArg::Text(s) => SoundTy::StaticValue(format!("{s:?}")),
                    TypeArg::Unit(s) => SoundTy::StaticValue(s.clone()),
                })
                .collect();
            return SoundTy::AppliedRecord(Arc::new(record), values);
        }
        return record;
    }
    named_scalar_ty(name, enums)
}

pub(super) fn type_expr_short_name(te: &TypeExpr) -> String {
    match te {
        TypeExpr::Named { path, .. } => path.join("."),
        other => format!("{other:?}"),
    }
}

pub(super) fn infer_list_literal_shape(expr: &Expr) -> Option<Vec<usize>> {
    let Expr::List { items, .. } = expr else {
        return None;
    };
    let mut dims = vec![items.len()];
    if let Some((_, first)) = items.first()
        && let Some(sub) = infer_list_literal_shape(first)
    {
        dims.extend(sub);
    }
    Some(dims)
}

pub(super) fn shape_matches_dims(shape: &ArrayShape, dims: &[usize]) -> bool {
    if shape.dims.len() != dims.len() {
        return false;
    }
    shape
        .dims
        .iter()
        .zip(dims.iter())
        .all(|(sd, &actual)| match sd {
            ShapeDim::Fixed(exp) => *exp == actual,
            ShapeDim::Named(_) => true,
        })
}

pub(super) fn check_record_literal_compat(
    actual: &SoundTy,
    expected: &SoundTy,
    records: &BTreeMap<String, SoundRecordDef>,
) -> bool {
    if let SoundTy::AppliedRecord(record, _) = expected {
        return check_record_literal_compat(actual, record, records);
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
        } else {
            defaults.is_some_and(|d| d.contains(k))
        }
    })
}

/// Render a checked type using PRPL notation for diagnostics and editor hints.
pub fn describe_sound_ty(ty: &SoundTy) -> String {
    match ty {
        SoundTy::Int(Some(lo), Some(hi)) => format!("int({lo}, {hi})"),
        SoundTy::Int(_, _) => "int".to_owned(),
        SoundTy::Float(u) if !u.is_dimensionless() => format!("float<{}>", u.format_canonical()),
        SoundTy::Float(_) => "float".to_owned(),
        SoundTy::Bool => "bool".to_owned(),
        SoundTy::Union(parts) => parts
            .iter()
            .map(describe_sound_ty)
            .collect::<Vec<_>>()
            .join(" | "),
        SoundTy::Text => "text".to_owned(),
        SoundTy::Void => "void".to_owned(),
        SoundTy::Null => "null".to_owned(),
        SoundTy::Data => "Data".to_owned(),
        SoundTy::List(inner) => format!("{}[]", describe_sound_ty(inner)),
        SoundTy::Array(inner, _) => format!("{}[..]", describe_sound_ty(inner)),
        SoundTy::Optional(inner) => format!("{}?", describe_sound_ty(inner)),
        SoundTy::Result(ok, err) => format!("{} or {err}", describe_sound_ty(ok)),
        SoundTy::Record { name, .. } => name.clone().unwrap_or_else(|| "record".to_owned()),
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
        SoundTy::Unknown => "unknown".to_owned(),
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
    match param {
        SoundTy::AppliedRecord(record, params) => {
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
        SoundTy::Generic(tp) => {
            subst.entry(tp.clone()).or_insert_with(|| arg.clone());
        }
        SoundTy::List(p) => {
            if let SoundTy::List(a) = arg {
                unify_generic(p, a, subst);
            }
        }
        SoundTy::Optional(p) => {
            if let SoundTy::Optional(a) = arg {
                unify_generic(p, a, subst);
            } else {
                unify_generic(p, arg, subst);
            }
        }
        SoundTy::Array(p, _) => {
            if let SoundTy::Array(a, _) = arg {
                unify_generic(p, a, subst);
            }
        }
        SoundTy::MutContainer(_, p) => {
            if let SoundTy::MutContainer(_, a) = arg {
                unify_generic(p, a, subst);
            }
        }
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
        SoundTy::MutContainer(k, inner) => {
            SoundTy::MutContainer(k.clone(), Box::new(substitute_sound_ty(inner, subst)))
        }
        other => other.clone(),
    }
}

pub(super) fn named_scalar_ty(name: &str, enums: &BTreeMap<String, BTreeSet<String>>) -> SoundTy {
    match name {
        "int" | "i64" | "i32" | "u64" | "u32" | "usize" => SoundTy::Int(None, None),
        "float" | "f64" | "f32" => SoundTy::Float(UnitDim::default()),
        "text" => SoundTy::Text,
        "bool" => SoundTy::Bool,
        "void" => SoundTy::Void,
        "null" => SoundTy::Null,
        "Data" => SoundTy::Data,
        other if enums.contains_key(other) => SoundTy::Enum(other.to_owned()),
        _ => SoundTy::Unknown,
    }
}
