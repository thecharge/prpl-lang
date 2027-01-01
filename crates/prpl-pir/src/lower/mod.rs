//! Exhaustive AST→PIR lowering for all Level 1–3 expressions, statements,
//! `T or E`, `if ... is`, closures, generators, `cap` loops, `mem.limit`,
//! pipelines, destructuring, and `std/*` calls (`Task 6.2`).

mod bits;
mod checks;
mod decl;
mod expr;
pub mod input;
mod slots;
mod stmt;

use crate::{PirBound, PirBuildMeta, PirLimits, PirModule};
use prpl_syntax::ast::{Expr, Item, LimitBound, Pattern, Program, StrPart, TypeArg, TypeExpr};
use prpl_syntax::bindings::{Bindings, collect_pattern_names};
use prpl_types::{CheckResult, Ty};
use std::collections::{BTreeMap, BTreeSet};

/// Lower a checked AST [`Program`] into a complete typed [`PirModule`].
pub fn lower_program(program: &Program, checked: &CheckResult) -> PirModule {
    let resolved = prpl_check::soundness::words::resolve(program, "");
    let http_lowered = prpl_expand::decorators::lower_http_routes(&resolved);
    let mut expanded = prpl_expand::decorators::lower_retries(http_lowered.as_ref());
    slots::resolve(&mut expanded);
    lower_resolved(&expanded, checked)
}

fn lower_resolved(program: &Program, checked: &CheckResult) -> PirModule {
    let mut ctx = LowerCtx::new(program, checked);
    let mut imports = Vec::new();
    let mut enums = BTreeMap::new();
    let mut functions = Vec::new();
    let mut externs = Vec::new();
    let mut main_stmts = Vec::new();
    let mut tests = Vec::new();
    let mut proves = Vec::new();
    let mut packed_records = BTreeSet::new();
    let mut record_aligns = BTreeMap::new();
    let mut record_field_c_types = BTreeMap::new();
    let mut record_field_arrays = BTreeMap::new();
    let mut type_checks = BTreeMap::new();

    for item in &program.items {
        let (outer_decs, inner) = match item {
            Item::Export {
                decorators, item, ..
            } => (decorators.as_slice(), item.as_ref()),
            other => (&[][..], other),
        };
        match inner {
            Item::Use { path, alias, .. } => {
                let effective = prpl_syntax::ast::import_name(path, alias.as_ref()).to_owned();
                imports.push((path.clone(), effective));
            }
            Item::TypeDecl(td) => {
                decl::collect_type_meta(
                    td,
                    &mut packed_records,
                    &mut record_aligns,
                    &mut record_field_c_types,
                    &mut record_field_arrays,
                );
                if let Some(tc) = ctx.lower_type_check(td) {
                    type_checks.insert(td.name.clone(), tc);
                }
            }
            Item::EnumDecl(ed) => {
                let variants = ed.variants.iter().map(|v| v.name.clone()).collect();
                enums.insert(ed.name.clone(), variants);
            }
            Item::ExternDecl(ex) => externs.push(decl::lower_extern(ex)),
            Item::FnDecl(fd) => functions.push(ctx.lower_fn(fd, outer_decs)),
            Item::TestDecl(td) => tests.push(ctx.lower_test(td)),
            Item::ProveDecl(pd) => proves.push(ctx.lower_prove(pd)),
            Item::Stmt(stmt) => main_stmts.push(ctx.lower_stmt(stmt)),
            Item::Export { .. } => {}
        }
    }

    type_checks.extend(ctx.nested_checks);
    PirModule {
        records: checked.records.clone(),
        record_field_c_types,
        record_field_arrays,
        type_checks,
        enums,
        packed_records,
        record_aligns,
        imports,
        externs,
        functions,
        main_stmts,
        tests,
        proves,
        build_meta: PirBuildMeta::default(),
    }
}

pub(super) struct LowerCtx<'a> {
    custom_decorators: BTreeSet<String>,
    standard_receivers: BTreeMap<&'a str, BTreeSet<prpl_syntax::Span>>,
    space: crate::array::MemorySpace,
    pub(super) checked: &'a CheckResult,
    return_limits: Option<PirLimits>,
    return_guard: Option<(prpl_syntax::range_guard::Guard, bool)>,
    return_check_ty: Option<(TypeExpr, bool)>,
    yield_guard: Option<prpl_syntax::range_guard::Guard>,
    yield_check_ty: Option<TypeExpr>,
    declarations: BTreeMap<&'a str, &'a prpl_syntax::ast::TypeDecl>,
    nested_checks: BTreeMap<String, crate::PirTypeCheck>,
    function_results: BTreeMap<&'a str, Option<&'a prpl_syntax::ast::RetType>>,
    bit_results: BTreeMap<&'a str, Option<prpl_syntax::bitwise::IntFormat>>,
    pub(super) vars: Bindings<Ty>,
    validated_types: BTreeMap<String, (TypeExpr, bool)>,
    pub(super) seen_fn_names: BTreeMap<String, usize>,
}

impl<'a> LowerCtx<'a> {
    fn new(program: &'a Program, checked: &'a CheckResult) -> Self {
        Self {
            custom_decorators: prpl_syntax::aliases::custom_decorators(program),
            checked,
            standard_receivers: prpl_syntax::aliases::standard_receivers(program),
            space: crate::array::MemorySpace::Host,
            return_limits: None,
            return_guard: None,
            return_check_ty: None,
            yield_guard: None,
            yield_check_ty: None,
            declarations: prpl_syntax::aliases::declarations(program),
            nested_checks: BTreeMap::new(),
            bit_results: bits::results(program),
            function_results: bits::function_results(program),
            vars: Bindings::default(),
            validated_types: BTreeMap::new(),
            seen_fn_names: BTreeMap::new(),
        }
    }

    pub(super) fn unique_fn_name(&mut self, base: &str) -> String {
        let count = self.seen_fn_names.entry(base.to_owned()).or_insert(0);
        let name = if *count == 0 {
            base.to_owned()
        } else {
            format!("{base}$overload{}", *count)
        };
        *count += 1;
        name
    }
}

pub(super) fn scale_int_unit(value: i64, unit: Option<&str>) -> i64 {
    if let Some(u) = unit
        && let Some(mult) = prpl_stdlib_meta::parse_mem_unit_multiplier(u)
        && let Ok(m_i64) = i64::try_from(mult)
    {
        return value.saturating_mul(m_i64);
    }
    value
}

pub(super) fn type_expr_to_ty(ty: &TypeExpr) -> Ty {
    use prpl_syntax::ast::LiteralType;
    match ty {
        TypeExpr::Literal(LiteralType::Text(_), _) => Ty::Text,
        TypeExpr::Literal(LiteralType::Bool(_), _) => Ty::Bool,
        TypeExpr::Literal(LiteralType::Int(_), _) => Ty::Int,
        TypeExpr::Named { path, args } => named_type(path, args),
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => type_expr_to_ty(base),
        TypeExpr::List(elem) | TypeExpr::Array { elem, .. } => {
            Ty::List(Box::new(type_expr_to_ty(elem)))
        }
        TypeExpr::Optional(inner) => type_expr_to_ty(inner),
        TypeExpr::Record(_)
        | TypeExpr::Mapped(_)
        | TypeExpr::Indexed { .. }
        | TypeExpr::Union(_)
        | TypeExpr::Intersection(_)
        | TypeExpr::Fn { .. } => Ty::Unknown,
    }
}

fn named_type(path: &[String], args: &[prpl_syntax::ast::TypeArg]) -> Ty {
    match path.last().map(String::as_str) {
        Some("int" | "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32") => Ty::Int,
        None | Some("isize" | "usize" | "u64" | "u128" | "u256" | "i128" | "i256") => Ty::Unknown,
        Some("float" | "f16" | "bf16" | "f32" | "f64") => Ty::Float,
        Some("decimal" | "Decimal") => Ty::Decimal,
        Some("bool") => Ty::Bool,
        Some("text") => Ty::Text,
        Some("void") => Ty::Void,
        Some("Data") => Ty::Data,
        Some("list" | "List") => {
            let inner = match args.first() {
                Some(prpl_syntax::ast::TypeArg::Type(t)) => type_expr_to_ty(t),
                _ => Ty::Unknown,
            };
            Ty::List(Box::new(inner))
        }
        Some(other) => Ty::Record(other.to_owned()),
    }
}

pub(super) fn type_expr_name(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::Named { path, .. } => path.join("."),
        TypeExpr::List(inner) | TypeExpr::Array { elem: inner, .. } => {
            format!("{}[]", type_expr_name(inner))
        }
        TypeExpr::Optional(inner) => format!("{}?", type_expr_name(inner)),
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => type_expr_name(base),
        TypeExpr::Literal(value, _) => format!("{value:?}"),
        TypeExpr::Record(_) | TypeExpr::Mapped(_) | TypeExpr::Indexed { .. } => "record".to_owned(),
        TypeExpr::Union(items) => items
            .iter()
            .map(type_expr_name)
            .collect::<Vec<_>>()
            .join(" | "),
        TypeExpr::Intersection(items) => items
            .iter()
            .map(type_expr_name)
            .collect::<Vec<_>>()
            .join(" & "),
        TypeExpr::Fn { .. } => "fn".to_owned(),
    }
}

pub(super) fn pattern_primary_name(pat: &Pattern) -> Option<String> {
    match pat {
        Pattern::Ident(n) => Some(n.clone()),
        _ => None,
    }
}

pub(super) fn extract_plain_str(expr: &Expr) -> Option<String> {
    if let Expr::Str { parts, .. } = expr {
        let mut s = String::new();
        for p in parts {
            if let StrPart::Literal(lit) = p {
                s.push_str(lit);
            }
        }
        Some(s)
    } else {
        None
    }
}

pub(super) fn numeric_bound(b: &LimitBound) -> Option<PirBound> {
    match b {
        LimitBound::Int(n) => Some(PirBound::Int(*n)),
        LimitBound::Float(f) => Some(PirBound::Float(*f)),
        LimitBound::Ident(_) => None,
    }
}

pub(super) fn extract_type_limits(ty: &TypeExpr) -> Option<PirLimits> {
    if let TypeExpr::Limits {
        lo, hi, message, ..
    } = ty
    {
        Some((
            lo.as_ref().and_then(numeric_bound),
            hi.as_ref().and_then(numeric_bound),
            message.clone(),
        ))
    } else {
        None
    }
}

pub(super) fn extract_type_args(ty: &TypeExpr) -> Vec<String> {
    match ty {
        TypeExpr::Named { args, .. } => args
            .iter()
            .filter_map(|a| match a {
                TypeArg::Text(s) | TypeArg::Unit(s) => Some(s.clone()),
                TypeArg::Int(n) => Some(n.to_string()),
                TypeArg::Float(f) => Some(f.to_string()),
                TypeArg::Type(_) => None,
            })
            .collect(),
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => extract_type_args(base),
        _ => Vec::new(),
    }
}
