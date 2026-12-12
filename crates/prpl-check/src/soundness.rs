//! Core soundness passes for Tasks 4.2, 4.3, and 4.4:
//! canonical record layouts & recursive boxing, variance (`E005`), opaque `Data`,
//! `any()` restriction, unchecked `T or E` (`E006`), `if ... is` narrowing & enum
//! exhaustiveness (`E008`), order-independent most-specific overloads (`E054`),
//! physical units (`E012`), static shapes, generic instantiation stacks, and
//! `cap` outer-write guards (`E004`).

use crate::units::{ArrayShape, ShapeDim, UnitDim};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{
    BinOp, Block, ElseBranch, Expr, FnDecl, ForKind, IsTarget, Item, LimitBound, Pattern, Program,
    Stmt, TypeArg, TypeDecl, TypeExpr,
};
use std::collections::{BTreeMap, BTreeSet};

/// Rich static type used by the soundness & overload engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundTy {
    /// Whole number with optional refinement range `(lo, hi)`.
    Int(Option<i64>, Option<i64>),
    /// Float with canonical compile-time physical unit (`1` = dimensionless).
    Float(UnitDim),
    /// UTF-8 text.
    Text,
    /// Boolean.
    Bool,
    /// Void/unit.
    Void,
    /// Opaque external input (`read(...)`) requiring `as T` before use.
    Data,
    /// Structural or nominal record with field map.
    Record {
        /// Optional declared type name.
        name: Option<String>,
        /// Field name -> type.
        fields: BTreeMap<String, SoundTy>,
        /// True when decorated with `@pack` or `@align` (nominal layout).
        nominal: bool,
    },
    /// Declared algebraic enum.
    Enum(String),
    /// Optional `T?`.
    Optional(Box<SoundTy>),
    /// Homogeneous list `T[]`.
    List(Box<SoundTy>),
    /// Fixed/symbolic multi-dimensional array `T[D1, D2]`.
    Array(Box<SoundTy>, ArrayShape),
    /// Fallible result `T or E`.
    Result(Box<SoundTy>, String),
    /// Strictly invariant mutable container (`Ring`, `Board`, `Map`, `Set`, `Buf`).
    MutContainer(String, Box<SoundTy>),
    /// Generic type parameter `T`.
    Generic(String),
    /// Null literal value (`null`), compatible only with `Optional(T)`.
    Null,
    /// Error/unknown sentinel.
    Unknown,
}

/// Canonical layout metadata for a declared record type (`S-TYP-6`, `S-TYP-7`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalRecordLayout {
    /// Record type name.
    pub name: String,
    /// True when `@pack` or `@align` keeps declared field order.
    pub is_nominal: bool,
    /// Field names in final C11 struct layout order.
    pub field_order: Vec<String>,
    /// True when type participates in a recursive cycle requiring region-slot boxing.
    pub needs_boxing: bool,
}

/// Specificity tier for order-independent overload resolution (`S-FN-5`, `E054`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OverloadSpecificity {
    /// Generic type parameter `T`.
    Generic = 1,
    /// Structural record supertype (fewer required fields).
    StructuralSuper = 2,
    /// Exact concrete match (highest priority).
    Exact = 3,
}

/// One candidate overload function signature.
#[derive(Debug, Clone)]
pub struct OverloadCandidate {
    /// Function name.
    pub name: String,
    /// First parameter type.
    pub first_param: SoundTy,
    /// Return type.
    pub ret: SoundTy,
    /// Source line.
    pub line: usize,
}

/// Compute canonical `(alignment DESC, name ASC)` layout for structural records
/// and preserve exact declared order for `@pack`/`@align` nominal records (`S-TYP-6`, `S-TYP-7`).
pub fn compute_record_layouts(program: &Program) -> BTreeMap<String, CanonicalRecordLayout> {
    let mut raw_records: BTreeMap<String, (&TypeDecl, bool)> = BTreeMap::new();
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::TypeDecl(td) => {
                let nominal = td
                    .decorators
                    .iter()
                    .any(|d| matches!(d.name.as_str(), "pack" | "align"));
                let mut refs = BTreeSet::new();
                collect_type_refs(&td.ty, &mut refs);
                edges.insert(td.name.clone(), refs);
                if matches!(td.ty, TypeExpr::Record(_)) {
                    raw_records.insert(td.name.clone(), (td, nominal));
                }
            }
            Item::EnumDecl(ed) => {
                let mut refs = BTreeSet::new();
                for v in &ed.variants {
                    for f in &v.fields {
                        collect_type_refs(f, &mut refs);
                    }
                }
                edges.insert(ed.name.clone(), refs);
            }
            _ => {}
        }
    }

    let recursive = find_recursive_types(&edges);
    let mut layouts = BTreeMap::new();
    for (name, (td, is_nominal)) in raw_records {
        let TypeExpr::Record(fields) = &td.ty else {
            continue;
        };
        let mut field_order: Vec<(usize, String)> = fields
            .iter()
            .map(|f| (type_alignment(&f.ty), f.name.clone()))
            .collect();
        if !is_nominal {
            // Canonical structural layout: (alignment DESC, name ASC).
            field_order.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        }
        layouts.insert(
            name.clone(),
            CanonicalRecordLayout {
                name: name.clone(),
                is_nominal,
                field_order: field_order.into_iter().map(|(_, n)| n).collect(),
                needs_boxing: recursive.contains(&name),
            },
        );
    }
    layouts
}

/// Detect recursive enum and record types requiring automatic slot boxing (`S-MEM-13`).
pub fn detect_recursive_types(program: &Program) -> BTreeSet<String> {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::TypeDecl(td) => {
                let mut refs = BTreeSet::new();
                collect_type_refs(&td.ty, &mut refs);
                edges.insert(td.name.clone(), refs);
            }
            Item::EnumDecl(ed) => {
                let mut refs = BTreeSet::new();
                for v in &ed.variants {
                    for f in &v.fields {
                        collect_type_refs(f, &mut refs);
                    }
                }
                edges.insert(ed.name.clone(), refs);
            }
            _ => {}
        }
    }
    find_recursive_types(&edges)
}

fn find_recursive_types(edges: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
    let mut rec = BTreeSet::new();
    for start in edges.keys() {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<&str> = edges
            .get(start)
            .into_iter()
            .flat_map(|s| s.iter().map(String::as_str))
            .collect();
        while let Some(cur) = stack.pop() {
            if cur == start {
                rec.insert(start.clone());
                break;
            }
            if seen.insert(cur)
                && let Some(nexts) = edges.get(cur)
            {
                stack.extend(nexts.iter().map(String::as_str));
            }
        }
    }
    rec
}

fn collect_type_refs(ty: &TypeExpr, out: &mut BTreeSet<String>) {
    match ty {
        TypeExpr::Named { path, args } => {
            if let Some(last) = path.last() {
                out.insert(last.clone());
            }
            for a in args {
                if let TypeArg::Type(inner) = a {
                    collect_type_refs(inner, out);
                }
            }
        }
        TypeExpr::List(i) | TypeExpr::Optional(i) | TypeExpr::Array { elem: i, .. } => {
            collect_type_refs(i, out);
        }
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => {
            collect_type_refs(base, out);
        }
        TypeExpr::Union(v) | TypeExpr::Intersection(v) => {
            for t in v {
                collect_type_refs(t, out);
            }
        }
        TypeExpr::Record(fields) => {
            for f in fields {
                collect_type_refs(&f.ty, out);
            }
        }
        TypeExpr::Fn { params, ret } => {
            for p in params {
                collect_type_refs(p, out);
            }
            if let Some(r) = ret {
                collect_type_refs(&r.ok_ty, out);
                if let Some(e) = &r.err_ty {
                    collect_type_refs(e, out);
                }
            }
        }
    }
}

fn type_alignment(ty: &TypeExpr) -> usize {
    match ty {
        TypeExpr::Named { path, .. } => match path.last().map(String::as_str) {
            Some("bool" | "u8" | "i8") => 1,
            Some("u16" | "i16" | "f16" | "bf16") => 2,
            Some("u32" | "i32" | "f32") => 4,
            _ => 8,
        },
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => type_alignment(base),
        _ => 8,
    }
}

/// Check sound type compatibility:
/// - Opaque `Data` NEVER coerces silently to concrete types (`E005`).
/// - Immutable reads allow covariant refinement & structural width subtyping.
/// - `is_mut == true` and mutable containers (`Ring`, `Board`, `Map`, `Set`, `Buf`) are strictly invariant (`E005`).
pub fn is_type_compatible(actual: &SoundTy, expected: &SoundTy, is_mut: bool) -> bool {
    if matches!(actual, SoundTy::Unknown) || matches!(expected, SoundTy::Unknown) {
        return true;
    }
    if matches!(expected, SoundTy::Generic(_)) {
        return true;
    }
    // Opaque Data cannot coerce to anything except Data without `as T`.
    if matches!(actual, SoundTy::Data) {
        return matches!(expected, SoundTy::Data);
    }
    if matches!(actual, SoundTy::Null) {
        return matches!(expected, SoundTy::Optional(_) | SoundTy::Null);
    }
    if is_mut {
        if let (SoundTy::List(a), SoundTy::List(_)) = (actual, expected)
            && matches!(a.as_ref(), SoundTy::Unknown)
        {
            return true;
        }
        return actual == expected;
    }
    match (actual, expected) {
        (SoundTy::Int(alo, ahi), SoundTy::Int(elo, ehi)) => {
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
        (SoundTy::Float(u1), SoundTy::Float(u2)) => u1 == u2,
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
        ) => {
            if (*anom || *enom) && an.is_some() && en.is_some() && an != en {
                return false;
            }
            // Covariant structural width subtyping for immutable records.
            ef.iter().all(|(k, et)| {
                af.get(k)
                    .is_some_and(|at| is_type_compatible(at, et, false))
            })
        }
        (a, b) => a == b,
    }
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

/// Run extended soundness checks across `program`:
/// `any()` scope restriction (`S-CHK-8`), `cap` outer-write guard (`E004`),
/// physical unit algebra (`E012`), unchecked `T or E` (`E006`), unchecked `T?` (`E005`),
/// opaque `Data` misuse (`E005`), and exhaustive enum `if ... is` narrowing (`E008`).
pub fn check_soundness_passes(program: &Program, file: &str) -> Vec<Diagnostic> {
    let mut ctx = SoundnessCtx::new(program, file);
    ctx.run(program);
    ctx.diags
}

type SoundFnSig = (Vec<(bool, SoundTy)>, SoundTy);

#[derive(Debug, Clone)]
struct SoundRecordDef {
    fields: BTreeMap<String, SoundTy>,
    defaults: BTreeSet<String>,
    has_tparams: bool,
    nominal: bool,
}

struct SoundnessCtx<'a> {
    file: &'a str,
    enums: BTreeMap<String, BTreeSet<String>>,
    enum_payloads: BTreeMap<(String, String), Vec<SoundTy>>,
    records: BTreeMap<String, SoundRecordDef>,
    fn_sigs: BTreeMap<String, Vec<SoundFnSig>>,
    fn_decls: BTreeMap<String, Vec<FnDecl>>,
    used_std: BTreeSet<String>,
    current_ret: Option<SoundTy>,
    handled_err_variants: BTreeMap<String, BTreeSet<String>>,
    diags: Vec<Diagnostic>,
}

impl<'a> SoundnessCtx<'a> {
    #[allow(clippy::too_many_lines)]
    fn new(program: &Program, file: &'a str) -> Self {
        let mut enums = BTreeMap::new();
        let mut enum_payloads = BTreeMap::new();
        let mut records = BTreeMap::new();
        let mut fn_sigs: BTreeMap<String, Vec<SoundFnSig>> = BTreeMap::new();
        let mut fn_decls: BTreeMap<String, Vec<FnDecl>> = BTreeMap::new();
        let mut used_std = BTreeSet::new();

        // Pass 1: collect enums, records, and std imports
        for item in &program.items {
            if let Item::Use { path, .. } = item
                && let Some(mod_name) = path.strip_prefix("std/")
            {
                used_std.insert(mod_name.to_owned());
            }
            let inner = match item {
                Item::Export { item, .. } => item.as_ref(),
                other => other,
            };
            if let Item::EnumDecl(ed) = inner {
                enums.insert(
                    ed.name.clone(),
                    ed.variants.iter().map(|v| v.name.clone()).collect(),
                );
            }
        }

        // Pass 2: collect enum payloads and record definitions
        let empty_tp = BTreeSet::new();
        for item in &program.items {
            let inner = match item {
                Item::Export { item, .. } => item.as_ref(),
                other => other,
            };
            if let Item::EnumDecl(ed) = inner {
                for v in &ed.variants {
                    let ptys = v
                        .fields
                        .iter()
                        .map(|t| lower_sound_ty_ctx(t, &enums, &records, &empty_tp))
                        .collect();
                    enum_payloads.insert((ed.name.clone(), v.name.clone()), ptys);
                }
            } else if let Item::TypeDecl(td) = inner
                && let TypeExpr::Record(fields) = &td.ty
            {
                let mut f_map = BTreeMap::new();
                let mut defaults = BTreeSet::new();
                let nominal = td
                    .decorators
                    .iter()
                    .any(|d| matches!(d.name.as_str(), "pack" | "align"));
                for f in fields {
                    let mut fty = lower_sound_ty_ctx(&f.ty, &enums, &records, &empty_tp);
                    if f.optional && !matches!(fty, SoundTy::Optional(_)) {
                        fty = SoundTy::Optional(Box::new(fty));
                    }
                    if f.optional || f.default.is_some() || matches!(fty, SoundTy::Optional(_)) {
                        defaults.insert(f.name.clone());
                    }
                    f_map.insert(f.name.clone(), fty);
                }
                records.insert(
                    td.name.clone(),
                    SoundRecordDef {
                        fields: f_map,
                        defaults,
                        has_tparams: !td.tparams.is_empty(),
                        nominal,
                    },
                );
            }
        }

        // Pass 3: collect function signatures and declarations
        for item in &program.items {
            let inner = match item {
                Item::Export { item, .. } => item.as_ref(),
                other => other,
            };
            if let Item::FnDecl(fd) = inner {
                let tp_set: BTreeSet<String> = fd.tparams.iter().map(|t| t.name.clone()).collect();
                let params = fd
                    .params
                    .iter()
                    .map(|p| {
                        (
                            p.is_mut,
                            lower_sound_ty_ctx(&p.ty, &enums, &records, &tp_set),
                        )
                    })
                    .collect();
                let ret = fd.ret.as_ref().map_or(SoundTy::Void, |r| {
                    let ok = lower_sound_ty_ctx(&r.ok_ty, &enums, &records, &tp_set);
                    if let Some(err) = &r.err_ty {
                        SoundTy::Result(Box::new(ok), type_expr_short_name(err))
                    } else {
                        ok
                    }
                });
                fn_sigs
                    .entry(fd.name.clone())
                    .or_default()
                    .push((params, ret));
                fn_decls
                    .entry(fd.name.clone())
                    .or_default()
                    .push(fd.clone());
            }
        }

        Self {
            file,
            enums,
            enum_payloads,
            records,
            fn_sigs,
            fn_decls,
            used_std,
            current_ret: None,
            handled_err_variants: BTreeMap::new(),
            diags: Vec::new(),
        }
    }

    fn run(&mut self, program: &Program) {
        let mut top_env: BTreeMap<String, SoundTy> = BTreeMap::new();
        for item in &program.items {
            match item {
                Item::FnDecl(fd) => self.check_fn(fd),
                Item::Export { item: inner, .. } => {
                    if let Item::FnDecl(fd) = inner.as_ref() {
                        self.check_fn(fd);
                    } else if let Item::Stmt(s) = inner.as_ref() {
                        self.check_stmt(s, &mut top_env, false, None);
                    }
                }
                Item::TestDecl(td) => {
                    let mut env = BTreeMap::new();
                    self.check_block(&td.body, &mut env, true, None);
                }
                Item::ProveDecl(pd) => {
                    let mut env = BTreeMap::new();
                    self.check_block(&pd.body, &mut env, true, None);
                }
                Item::Stmt(s) => self.check_stmt(s, &mut top_env, false, None),
                _ => {}
            }
        }
    }

    fn check_fn(&mut self, fd: &FnDecl) {
        let tp_set: BTreeSet<String> = fd.tparams.iter().map(|t| t.name.clone()).collect();
        let mut env = BTreeMap::new();
        for p in &fd.params {
            if let Pattern::Ident(name) = &p.pat {
                env.insert(
                    name.clone(),
                    lower_sound_ty_ctx(&p.ty, &self.enums, &self.records, &tp_set),
                );
            }
        }
        let ret_ty = fd.ret.as_ref().map_or(SoundTy::Void, |r| {
            let ok = lower_sound_ty_ctx(&r.ok_ty, &self.enums, &self.records, &tp_set);
            if let Some(err) = &r.err_ty {
                SoundTy::Result(Box::new(ok), type_expr_short_name(err))
            } else {
                ok
            }
        });
        let prev_ret = self.current_ret.replace(ret_ty);
        let prev_handled = std::mem::take(&mut self.handled_err_variants);
        self.check_block(&fd.body, &mut env, false, None);
        self.check_enum_exhaustiveness(&fd.body, &env);
        self.handled_err_variants = prev_handled;
        self.current_ret = prev_ret;
    }

    fn check_block(
        &mut self,
        block: &Block,
        env: &mut BTreeMap<String, SoundTy>,
        allow_any: bool,
        cap_outer: Option<&BTreeSet<String>>,
    ) {
        for stmt in &block.stmts {
            self.check_stmt(stmt, env, allow_any, cap_outer);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn check_stmt(
        &mut self,
        stmt: &Stmt,
        env: &mut BTreeMap<String, SoundTy>,
        allow_any: bool,
        cap_outer: Option<&BTreeSet<String>>,
    ) {
        match stmt {
            Stmt::Let {
                is_mut,
                pat,
                ty,
                value,
                line,
                ..
            } => self.check_let_stmt(
                *is_mut,
                pat,
                ty.as_ref(),
                value,
                *line,
                env,
                allow_any,
                cap_outer,
            ),
            Stmt::Assign {
                target,
                value,
                line,
                ..
            } => {
                if let Expr::Ident { name, .. } = target
                    && let Some(outer) = cap_outer
                    && outer.contains(name)
                {
                    self.diags.push(Diagnostic::error(
                        "E004",
                        self.file,
                        *line,
                        format!("cap loop cannot write outer value '{name}'"),
                        "Concurrent cap iterations cannot mutate outside bindings.",
                        "Yield values from the cap loop or use a Board<T>.",
                    ));
                }
                let _ = self.infer_expr(value, env, allow_any, cap_outer);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => self.check_if_stmt(
                cond,
                then_block,
                else_branch.as_ref(),
                env,
                allow_any,
                cap_outer,
            ),
            Stmt::Expr { expr, .. }
            | Stmt::Yield { value: expr, .. }
            | Stmt::Defer { expr, .. } => {
                let _ = self.infer_expr(expr, env, allow_any, cap_outer);
            }
            Stmt::Return {
                value: Some(v),
                line,
            } => {
                let got = self.infer_expr(v, env, allow_any, cap_outer);
                if let Some(expected) = &self.current_ret {
                    let exp_ok = match expected {
                        SoundTy::Result(ok, _) => ok.as_ref(),
                        other => other,
                    };
                    if let (SoundTy::Float(u1), SoundTy::Float(u2)) = (&got, exp_ok)
                        && u1 != u2
                    {
                        self.diags.push(Diagnostic::error(
                            "E012",
                            self.file,
                            *line,
                            format!(
                                "return unit '{}' does not match declared '{}'",
                                u1.format_canonical(),
                                u2.format_canonical()
                            ),
                            "Both sides must have the same unit.",
                            "Convert the value to the declared unit before returning.",
                        ));
                    }
                }
            }
            Stmt::Exit {
                message: Some(v), ..
            } => {
                let _ = self.infer_expr(v, env, allow_any, cap_outer);
            }
            _ => {}
        }
    }

    fn check_if_stmt(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&ElseBranch>,
        env: &mut BTreeMap<String, SoundTy>,
        allow_any: bool,
        cap_outer: Option<&BTreeSet<String>>,
    ) {
        let _ = self.infer_expr(cond, env, allow_any, cap_outer);
        let mut then_env = env.clone();
        if let Expr::Is {
            expr,
            target: IsTarget::Named { path, .. },
            ..
        } = cond
            && let Expr::Ident { name, .. } = expr.as_ref()
            && path.len() == 1
        {
            then_env.insert(name.clone(), named_scalar_ty(&path[0], &self.enums));
        }
        self.check_block(then_block, &mut then_env, allow_any, cap_outer);
        let then_exits = then_block
            .stmts
            .iter()
            .any(|s| matches!(s, Stmt::Return { .. } | Stmt::Exit { .. }));
        if then_exits
            && let Expr::Is { expr, target, .. } = cond
            && let Expr::Ident { name, .. } = expr.as_ref()
            && let Some(cur_ty) = env.get(name).cloned()
        {
            match (target, cur_ty) {
                (IsTarget::Null, SoundTy::Optional(inner)) => {
                    env.insert(name.clone(), *inner);
                }
                (IsTarget::Named { path, .. }, SoundTy::Result(inner, err_name)) => {
                    if path.len() == 1 {
                        env.insert(name.clone(), *inner);
                    } else if path.len() == 2 && path[0] == err_name {
                        let handled = self.handled_err_variants.entry(name.clone()).or_default();
                        handled.insert(path[1].clone());
                        if let Some(all_variants) = self.enums.get(&err_name)
                            && all_variants.is_subset(handled)
                        {
                            env.insert(name.clone(), *inner);
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(eb) = else_branch {
            let mut else_env = env.clone();
            match eb {
                ElseBranch::Block(b) => self.check_block(b, &mut else_env, allow_any, cap_outer),
                ElseBranch::ElseIf(inner) => {
                    self.check_stmt(inner, &mut else_env, allow_any, cap_outer);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn check_let_stmt(
        &mut self,
        is_mut: bool,
        pat: &Pattern,
        ty: Option<&TypeExpr>,
        value: &Expr,
        line: usize,
        env: &mut BTreeMap<String, SoundTy>,
        allow_any: bool,
        cap_outer: Option<&BTreeSet<String>>,
    ) {
        let actual = self.infer_expr(value, env, allow_any, cap_outer);
        let empty_tp = BTreeSet::new();
        let declared = ty.map(|t| lower_sound_ty_ctx(t, &self.enums, &self.records, &empty_tp));
        if let Some(exp) = &declared {
            // Static multi-dimensional array literal shape check (S-TYP-35)
            if let SoundTy::Array(_, exp_shape) = exp
                && let Some(lit_dims) = infer_list_literal_shape(value)
                && !shape_matches_dims(exp_shape, &lit_dims)
            {
                self.diags.push(Diagnostic::error(
                    "E005",
                    self.file,
                    line,
                    "array literal shape does not match declared array dimensions",
                    "Every fixed axis length must match the declared shape.",
                    "Adjust the literal elements or declared array shape.",
                ));
            }
            let is_int_range_check =
                matches!((&actual, exp), (SoundTy::Int(_, _), SoundTy::Int(_, _)));
            let is_literal_mut_list = is_mut
                && matches!(
                    (&actual, exp),
                    (SoundTy::List(a), SoundTy::List(e))
                        if matches!((a.as_ref(), e.as_ref()), (SoundTy::Int(_, _), SoundTy::Int(_, _)))
                );
            let is_array_literal =
                matches!(exp, SoundTy::Array(_, _)) && matches!(actual, SoundTy::List(_));
            let is_record_with_defaults = check_record_literal_compat(&actual, exp, &self.records);
            if matches!(actual, SoundTy::Result(_, _)) && !matches!(exp, SoundTy::Result(_, _)) {
                self.diags.push(Diagnostic::error(
                    "E006",
                    self.file,
                    line,
                    "fallible result used without `or` or `is`",
                    "A `T or E` value must be handled before use.",
                    "Handle the error with `or return`, `or default`, or `if x is`.",
                ));
            } else if !is_int_range_check
                && !is_literal_mut_list
                && !is_array_literal
                && !is_record_with_defaults
                && !is_type_compatible(&actual, exp, is_mut)
            {
                let (code, msg) = classify_type_mismatch(&actual, exp, "`let` binding");
                self.diags.push(Diagnostic::error(
                    code,
                    self.file,
                    line,
                    msg,
                    format!(
                        "Expected `{}`, got `{}` (strict type and `mut` invariance apply).",
                        describe_sound_ty(exp),
                        describe_sound_ty(&actual)
                    ),
                    "Convert the value explicitly or match the declared type.",
                ));
            }
        }
        if let Pattern::Ident(name) = pat {
            env.insert(name.clone(), declared.unwrap_or(actual));
        }
    }

    #[allow(clippy::too_many_lines)]
    fn infer_expr(
        &mut self,
        expr: &Expr,
        env: &BTreeMap<String, SoundTy>,
        allow_any: bool,
        cap_outer: Option<&BTreeSet<String>>,
    ) -> SoundTy {
        match expr {
            Expr::Int { value, .. } => SoundTy::Int(Some(*value), Some(*value)),
            Expr::Float { unit, .. } => {
                let dim = unit
                    .as_deref()
                    .and_then(|u| UnitDim::parse(u).ok())
                    .unwrap_or_default();
                SoundTy::Float(dim)
            }
            Expr::Bool { .. } => SoundTy::Bool,
            Expr::Null { .. } => SoundTy::Null,
            Expr::Str { .. } => SoundTy::Text,
            Expr::Ident { name, .. } => env.get(name).cloned().unwrap_or(SoundTy::Unknown),
            Expr::Unary { op, expr, line } => {
                let inner = self.infer_expr(expr, env, allow_any, cap_outer);
                match op {
                    prpl_syntax::ast::UnaryOp::Not => SoundTy::Bool,
                    prpl_syntax::ast::UnaryOp::Neg => {
                        if !matches!(
                            inner,
                            SoundTy::Int(_, _)
                                | SoundTy::Float(_)
                                | SoundTy::Generic(_)
                                | SoundTy::Unknown
                        ) {
                            self.diags.push(Diagnostic::error(
                                "E005",
                                self.file,
                                *line,
                                "unary minus requires a number",
                                "Only int or float values can be negated.",
                                "Use a numeric value with `-`.",
                            ));
                            return SoundTy::Unknown;
                        }
                        inner
                    }
                }
            }
            Expr::List { items, line } => {
                let mut elem_ty = SoundTy::Unknown;
                for (is_spread, item) in items {
                    let raw_t = self.infer_expr(item, env, allow_any, cap_outer);
                    let t = if *is_spread {
                        match raw_t {
                            SoundTy::List(inner) | SoundTy::Array(inner, _) => *inner,
                            other => other,
                        }
                    } else {
                        raw_t
                    };
                    let t = match t {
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
                    };
                    if elem_ty == SoundTy::Unknown {
                        elem_ty = t;
                    } else if t != SoundTy::Unknown
                        && !matches!((&elem_ty, &t), (SoundTy::Int(_, _), SoundTy::Int(_, _)))
                        && !is_type_compatible(&t, &elem_ty, false)
                        && !is_type_compatible(&elem_ty, &t, false)
                    {
                        self.diags.push(Diagnostic::error(
                            "E005",
                            self.file,
                            *line,
                            "list elements must have the same type",
                            "Every item in a PRPL list shares one element type.",
                            "Keep all list items the same type.",
                        ));
                    }
                }
                SoundTy::List(Box::new(elem_ty))
            }
            Expr::Record { fields, .. } => {
                let mut map = BTreeMap::new();
                let mut has_spread = false;
                for f in fields {
                    match f {
                        prpl_syntax::ast::RecordFieldInit::Spread(e) => {
                            has_spread = true;
                            let _ = self.infer_expr(e, env, allow_any, cap_outer);
                        }
                        prpl_syntax::ast::RecordFieldInit::Field { name, value } => {
                            let ft = self.infer_expr(value, env, allow_any, cap_outer);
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
            Expr::Field { value, field, line } => {
                if let Expr::Ident { name: mod_name, .. } = value.as_ref()
                    && self.used_std.contains(mod_name)
                    && !std_module_has_member(mod_name, field)
                {
                    self.diags.push(Diagnostic::error(
                        "E002",
                        self.file,
                        *line,
                        format!("{mod_name}.{field} is not defined"),
                        format!("The standard module std/{mod_name} has no export named {field}."),
                        format!("Check the exported names of std/{mod_name}."),
                    ));
                    return SoundTy::Unknown;
                }
                let base_ty = self.infer_expr(value, env, allow_any, cap_outer);
                if matches!(base_ty, SoundTy::Result(_, _)) {
                    self.diags.push(Diagnostic::error(
                        "E006",
                        self.file,
                        *line,
                        "fallible result used without or or is",
                        "A T or E value must be handled before reading fields.",
                        "Handle the error with or return, or default, or if x is.",
                    ));
                    return SoundTy::Unknown;
                }
                if let SoundTy::Record { fields, .. } = base_ty {
                    return fields.get(field).cloned().unwrap_or(SoundTy::Unknown);
                }
                SoundTy::Unknown
            }
            Expr::Index {
                value,
                indices,
                line,
            } => {
                let base_ty = self.infer_expr(value, env, allow_any, cap_outer);
                for (axis, idx) in indices.iter().enumerate() {
                    if let prpl_syntax::ast::IndexItem::Single(idx_expr) = idx {
                        let _ = self.infer_expr(idx_expr, env, allow_any, cap_outer);
                        if let SoundTy::Array(_, ref shape) = base_ty
                            && let Expr::Int { value: iv, .. } = idx_expr
                            && let Some(ShapeDim::Fixed(dim_len)) = shape.dims.get(axis)
                            && (*iv < 0 || usize::try_from(*iv).is_ok_and(|u| u >= *dim_len))
                        {
                            self.diags.push(Diagnostic::error(
                                "E005",
                                self.file,
                                *line,
                                format!(
                                    "axis {axis} index {iv} is out of bounds for size {dim_len}"
                                ),
                                "Array dimensions are statically checked against constant indices.",
                                format!(
                                    "Use an index between 0 and {}.",
                                    dim_len.saturating_sub(1)
                                ),
                            ));
                        }
                    }
                }
                let has_slice = indices
                    .iter()
                    .any(|idx| matches!(idx, prpl_syntax::ast::IndexItem::Slice { .. }));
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
                                    if matches!(idx, prpl_syntax::ast::IndexItem::Slice { .. }) {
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
            Expr::Pipe { left, right, line } => {
                let left_ty = self.infer_expr(left, env, allow_any, cap_outer);
                if let Expr::Call { callee, args, .. } = right.as_ref()
                    && let Expr::Ident { name, .. } = callee.as_ref()
                    && name == "filter"
                    && let Some((_, Expr::Lambda { params, body, .. })) = args.first()
                {
                    let mut lam_env = env.clone();
                    let elem_ty = match &left_ty {
                        SoundTy::List(e) => e.as_ref().clone(),
                        _ => SoundTy::Unknown,
                    };
                    if let Some((Pattern::Ident(pname), _)) = params.first() {
                        lam_env.insert(pname.clone(), elem_ty);
                    }
                    let pred_ty = match body {
                        prpl_syntax::ast::LambdaBody::Expr(e) => {
                            self.infer_expr(e, &lam_env, allow_any, cap_outer)
                        }
                        prpl_syntax::ast::LambdaBody::Block(_) => SoundTy::Unknown,
                    };
                    if pred_ty != SoundTy::Unknown && pred_ty != SoundTy::Bool {
                        self.diags.push(Diagnostic::error(
                            "E005",
                            self.file,
                            *line,
                            "filter predicate must return bool",
                            "filter keeps items where the predicate returns true.",
                            "Return a bool comparison from the filter lambda.",
                        ));
                    }
                    return left_ty;
                }
                self.infer_expr(right, env, allow_any, cap_outer)
            }
            Expr::As { expr, ty, .. } => {
                let _ = self.infer_expr(expr, env, allow_any, cap_outer);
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
            Expr::Or { left, action, line } => {
                let left_ty = self.infer_expr(left, env, allow_any, cap_outer);
                let base = match &left_ty {
                    SoundTy::Result(ok, err_name) => {
                        if let prpl_syntax::ast::OrAction::Default(_) = action
                            && self.enums.contains_key(err_name)
                        {
                            self.diags.push(Diagnostic::warning(
                                "W001",
                                self.file,
                                *line,
                                format!("the default after `or` hides the error {err_name}"),
                                "A typed error says what went wrong. A default throws that away.",
                                "Check it with `is`, or use `or return` to pass it on.",
                            ));
                        }
                        ok.as_ref().clone()
                    }
                    SoundTy::Optional(ok) => ok.as_ref().clone(),
                    other => other.clone(),
                };
                if let prpl_syntax::ast::OrAction::Default(def) = action {
                    let def_ty = self.infer_expr(def, env, allow_any, cap_outer);
                    let both_ints =
                        matches!((&def_ty, &base), (SoundTy::Int(_, _), SoundTy::Int(_, _)));
                    if base != SoundTy::Unknown
                        && def_ty != SoundTy::Unknown
                        && !both_ints
                        && !is_type_compatible(&def_ty, &base, false)
                    {
                        self.diags.push(Diagnostic::error(
                            "E005",
                            self.file,
                            *line,
                            "default value after `or` has incompatible type",
                            "Both sides of `or` give one value, so they need one type.",
                            "Use a default of the same type.",
                        ));
                    }
                }
                base
            }
            Expr::Binary {
                op,
                left,
                right,
                line,
            } => self.infer_binary(*op, left, right, *line, env, allow_any, cap_outer),
            Expr::Call { callee, args, line } => {
                self.infer_call(callee, args, *line, env, allow_any, cap_outer)
            }
            Expr::For { kind, body, .. } => {
                let mut inner_env = env.clone();
                let mut outer_set = cap_outer.cloned().unwrap_or_default();
                let next_cap = if let ForKind::Each { pat, iter, cap } = kind {
                    let iter_ty = self.infer_expr(iter, env, allow_any, cap_outer);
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
                        cap_outer.cloned()
                    }
                } else {
                    cap_outer.cloned()
                };
                self.check_block(body, &mut inner_env, allow_any, next_cap.as_ref());
                if body.stmts.iter().any(|s| matches!(s, Stmt::Yield { .. })) {
                    SoundTy::List(Box::new(SoundTy::Unknown))
                } else {
                    SoundTy::Void
                }
            }
            _ => SoundTy::Unknown,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn infer_binary(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        line: usize,
        env: &BTreeMap<String, SoundTy>,
        allow_any: bool,
        cap_outer: Option<&BTreeSet<String>>,
    ) -> SoundTy {
        let lt = self.infer_expr(left, env, allow_any, cap_outer);
        let rt = self.infer_expr(right, env, allow_any, cap_outer);
        let is_null_cmp = matches!(op, BinOp::Eq | BinOp::Ne)
            && (matches!(lt, SoundTy::Null) || matches!(rt, SoundTy::Null));
        if !is_null_cmp
            && (matches!(lt, SoundTy::Optional(_)) || matches!(rt, SoundTy::Optional(_)))
        {
            self.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                "optional value used without null check",
                "An optional T? must be checked before arithmetic or comparison.",
                "Unwrap with or default or check with if x is null.",
            ));
            return SoundTy::Unknown;
        }
        if matches!(lt, SoundTy::Result(_, _)) || matches!(rt, SoundTy::Result(_, _)) {
            self.diags.push(Diagnostic::error(
                "E006",
                self.file,
                line,
                "fallible result used without or or is",
                "Handle a T or E value before using it in an expression.",
                "Add or return or or default.",
            ));
            return SoundTy::Unknown;
        }
        if matches!(lt, SoundTy::Data) || matches!(rt, SoundTy::Data) {
            self.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                "opaque Data must be validated with as T",
                "External untyped Data cannot be used directly in operations.",
                "Validate the value using raw as T first.",
            ));
            return SoundTy::Unknown;
        }
        if let (SoundTy::Float(u1), SoundTy::Float(u2)) = (&lt, &rt) {
            return self.infer_float_unit_binary(op, u1, u2, line);
        }
        if let (SoundTy::Array(e1, s1), SoundTy::Array(_, s2)) = (&lt, &rt) {
            match s1.broadcast(s2) {
                Ok(shape) => return SoundTy::Array(e1.clone(), shape),
                Err(why) => {
                    self.diags.push(Diagnostic::error(
                        "E005",
                        self.file,
                        line,
                        "incompatible static array shapes",
                        why,
                        "Ensure array dimensions match or broadcast cleanly.",
                    ));
                    return SoundTy::Unknown;
                }
            }
        }
        if matches!(
            op,
            BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::And
                | BinOp::Or
        ) {
            return SoundTy::Bool;
        }
        if matches!(op, BinOp::Mul | BinOp::Div | BinOp::Pow)
            && (matches!(lt, SoundTy::Unknown) || matches!(rt, SoundTy::Unknown))
        {
            return SoundTy::Unknown;
        }
        lt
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
                    self.diags.push(Diagnostic::error(
                        "E012",
                        self.file,
                        line,
                        format!(
                            "physical units '{}' and '{}' do not match",
                            u1.format_canonical(),
                            u2.format_canonical()
                        ),
                        "Only identical physical units can be added or compared.",
                        "Convert both operands to the same physical unit.",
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

    #[allow(clippy::too_many_lines)]
    fn infer_call(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
        env: &BTreeMap<String, SoundTy>,
        allow_any: bool,
        cap_outer: Option<&BTreeSet<String>>,
    ) -> SoundTy {
        let arg_tys: Vec<SoundTy> = args
            .iter()
            .map(|(_, a)| self.infer_expr(a, env, allow_any, cap_outer))
            .collect();
        if let Expr::Field { value, field, .. } = callee {
            if let Expr::Ident { name: mod_name, .. } = value.as_ref() {
                if self.used_std.contains(mod_name) && !std_module_has_member(mod_name, field) {
                    self.diags.push(Diagnostic::error(
                        "E002",
                        self.file,
                        line,
                        format!("{mod_name}.{field} is not defined"),
                        format!("The standard module std/{mod_name} has no export named {field}."),
                        format!("Check the exported names of std/{mod_name}."),
                    ));
                    return SoundTy::Unknown;
                }
                if let Some(payload_tys) = self
                    .enum_payloads
                    .get(&(mod_name.clone(), field.clone()))
                    .cloned()
                {
                    for (exp_ty, arg_ty) in payload_tys.iter().zip(arg_tys.iter()) {
                        if !is_type_compatible(arg_ty, exp_ty, false) {
                            self.diags.push(Diagnostic::error(
                                "E005",
                                self.file,
                                line,
                                format!("wrong payload type for {mod_name}.{field}"),
                                "Enum variant payload arguments must match the declared types.",
                                "Pass a value of the declared payload type.",
                            ));
                        }
                    }
                    return SoundTy::Enum(mod_name.clone());
                }
                match (mod_name.as_str(), field.as_str()) {
                    ("board", "put") => {
                        if let (Some(SoundTy::MutContainer(k, elem)), Some(val_ty)) =
                            (arg_tys.first(), arg_tys.get(2))
                            && k == "Board"
                            && !is_type_compatible(val_ty, elem, false)
                        {
                            self.diags.push(Diagnostic::error(
                                "E005",
                                self.file,
                                line,
                                "board.put value does not match Board element type",
                                "A Board<T> only accepts values of type T.",
                                "Store a value matching the Board element type.",
                            ));
                        }
                        return SoundTy::Void;
                    }
                    ("queue", "pop") => {
                        if let Some(SoundTy::MutContainer(k, elem)) = arg_tys.first()
                            && k == "Ring"
                        {
                            return SoundTy::Optional(elem.clone());
                        }
                        return SoundTy::Unknown;
                    }
                    ("http", "get" | "post" | "put" | "delete" | "request") => {
                        return SoundTy::Result(Box::new(SoundTy::Unknown), "HttpError".to_owned());
                    }
                    ("db", "query" | "query_with") => {
                        return SoundTy::Result(
                            Box::new(SoundTy::List(Box::new(SoundTy::Unknown))),
                            "DbError".to_owned(),
                        );
                    }
                    ("mem", "limit") => {
                        if let Some((_, budget_expr)) = args.first() {
                            self.validate_mem_limit_budget(budget_expr, line);
                        }
                        return SoundTy::Result(
                            Box::new(SoundTy::Unknown),
                            "MemoryError".to_owned(),
                        );
                    }
                    ("mem", "used" | "peak" | "rss_bytes") => {
                        return SoundTy::Int(None, None);
                    }
                    _ => {}
                }
            }
            return SoundTy::Unknown;
        }
        let Expr::Ident { name, .. } = callee else {
            return SoundTy::Unknown;
        };
        if name == "any" && !allow_any {
            self.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                "any() is only allowed inside test or prove blocks",
                "Production code cannot call any() value generators.",
                "Move any() into a test or prove block.",
            ));
            return SoundTy::Unknown;
        }
        if name == "read" {
            return SoundTy::Data;
        }
        if name == "read_lines" || name == "read_chunks" {
            return SoundTy::List(Box::new(SoundTy::Text));
        }
        if name == "now_ms" || name == "now_ns" {
            return SoundTy::Int(None, None);
        }
        if name == "matmul"
            && let (Some(SoundTy::Array(el, sa)), Some(SoundTy::Array(_, sb))) =
                (arg_tys.first(), arg_tys.get(1))
            && sa.dims.len() == 2
            && sb.dims.len() == 2
        {
            if sa.dims[1] != sb.dims[0] {
                self.diags.push(Diagnostic::error(
                    "E005",
                    self.file,
                    line,
                    "matmul inner array dimensions do not match",
                    "Matrix multiplication requires (M, K) x (K, N).",
                    "Transpose or reshape one of the matrices so inner dimensions match.",
                ));
            }
            return SoundTy::Array(
                el.clone(),
                ArrayShape {
                    dims: vec![sa.dims[0].clone(), sb.dims[1].clone()],
                },
            );
        }
        if let Some(sigs) = self.fn_sigs.get(name).cloned()
            && let Some(decls) = self.fn_decls.get(name).cloned()
        {
            let has_spread = args.iter().any(|(sp, _)| *sp);
            if !has_spread {
                let arity_ok = decls.iter().any(|d| {
                    let min_args = d
                        .params
                        .iter()
                        .filter(|p| p.default.is_none() && !p.optional && !p.is_rest)
                        .count();
                    let has_rest = d.params.iter().any(|p| p.is_rest);
                    args.len() >= min_args && (has_rest || args.len() <= d.params.len())
                });
                if !arity_ok {
                    self.diags.push(Diagnostic::error(
                        "E005",
                        self.file,
                        line,
                        format!("wrong number of arguments in call to '{name}'"),
                        "The call passes a different number of arguments than declared.",
                        "Pass the declared number of arguments.",
                    ));
                    return SoundTy::Unknown;
                }
            }
            // Select matching overload when multiple overloads exist
            let chosen_idx = if sigs.len() > 1 {
                sigs.iter()
                    .position(|(params, _)| {
                        let mut s = BTreeMap::new();
                        params
                            .iter()
                            .zip(arg_tys.iter())
                            .all(|((is_mut, exp), arg)| {
                                unify_generic(exp, arg, &mut s);
                                let res = substitute_sound_ty(exp, &s);
                                is_type_compatible(arg, &res, *is_mut)
                            })
                    })
                    .unwrap_or(0)
            } else {
                0
            };
            if let Some(((params, ret), decl)) = sigs.get(chosen_idx).zip(decls.get(chosen_idx)) {
                let mut subst: BTreeMap<String, SoundTy> = BTreeMap::new();
                for ((is_mut, exp_ty), (arg_ty, (_, arg_expr))) in
                    params.iter().zip(arg_tys.iter().zip(args))
                {
                    if *is_mut
                        && let Expr::Ident { name: aname, .. } = arg_expr
                        && let Some(outer) = cap_outer
                        && outer.contains(aname)
                    {
                        self.diags.push(Diagnostic::error(
                            "E004",
                            self.file,
                            line,
                            format!("`cap` loop cannot pass outer '{aname}' as `mut`"),
                            "Concurrent `cap` iterations cannot pass outside bindings as `mut`.",
                            "Copy the value or collect results with `yield`.",
                        ));
                    }
                    unify_generic(exp_ty, arg_ty, &mut subst);
                    let resolved_exp = substitute_sound_ty(exp_ty, &subst);
                    let rest_compat = matches!(&resolved_exp, SoundTy::List(inner) if is_type_compatible(arg_ty, inner, false));
                    if !is_type_compatible(arg_ty, &resolved_exp, *is_mut) && !rest_compat {
                        let (code, msg) = classify_type_mismatch(
                            arg_ty,
                            &resolved_exp,
                            &format!("call to '{name}'"),
                        );
                        self.diags.push(Diagnostic::error(
                            code,
                            self.file,
                            line,
                            msg,
                            format!(
                                "Expected `{}`, got `{}` (check `Data` boundary or `mut` invariance).",
                                describe_sound_ty(&resolved_exp),
                                describe_sound_ty(arg_ty)
                            ),
                            "Pass a value matching the parameter type.",
                        ));
                    }
                }
                // If generic function instantiated with concrete types, check body with concrete bindings!
                if !decl.tparams.is_empty() && !subst.is_empty() {
                    let mut inst_env = BTreeMap::new();
                    for (p, (_, pty)) in decl.params.iter().zip(params.iter()) {
                        if let Pattern::Ident(pname) = &p.pat {
                            inst_env.insert(pname.clone(), substitute_sound_ty(pty, &subst));
                        }
                    }
                    let prev_ret = self.current_ret.replace(substitute_sound_ty(ret, &subst));
                    self.check_block(&decl.body, &mut inst_env, allow_any, None);
                    self.current_ret = prev_ret;
                }
                return substitute_sound_ty(ret, &subst);
            }
        }
        SoundTy::Unknown
    }

    fn emit_mem_budget_err(&mut self, code: &str, line: usize, msg: String, why: &str, fix: &str) {
        self.diags
            .push(Diagnostic::error(code, self.file, line, msg, why, fix));
    }

    fn validate_mem_limit_budget(&mut self, expr: &Expr, line: usize) {
        match expr {
            Expr::Int { value, unit, .. } if *value <= 0 => self.emit_mem_budget_err(
                "E045",
                line,
                "mem.limit budget must be greater than zero".to_owned(),
                "A zero or negative memory budget cannot run any allocation.",
                "Pass a positive unit literal such as 14<MB> or 64<KB>.",
            ),
            Expr::Int { unit: Some(u), .. }
                if prpl_stdlib::parse_mem_unit_multiplier(u).is_none() =>
            {
                self.emit_mem_budget_err(
                    "E012",
                    line,
                    format!("invalid memory unit '<{u}>' in mem.limit"),
                    "mem.limit requires a byte unit (B, KB, MB, GB, TB, KiB, MiB, GiB, TiB).",
                    "Use a byte unit literal such as 14<MB> or 512<KB>.",
                );
            }
            Expr::Float { value, .. } if *value <= 0.0 => self.emit_mem_budget_err(
                "E045",
                line,
                "mem.limit budget must be greater than zero".to_owned(),
                "A zero or negative memory budget cannot run any allocation.",
                "Pass a positive unit literal such as 14<MB> or 64<KB>.",
            ),
            Expr::Float { unit, .. }
                if unit
                    .as_deref()
                    .is_none_or(|u| prpl_stdlib::parse_mem_unit_multiplier(u).is_none()) =>
            {
                self.emit_mem_budget_err(
                    "E012",
                    line,
                    "invalid memory unit in mem.limit".to_owned(),
                    "mem.limit requires an integer or byte unit (B, KB, MB, GB, TB).",
                    "Use a byte unit literal such as 14<MB> or 64<KB>.",
                );
            }
            Expr::Unary {
                op: prpl_syntax::ast::UnaryOp::Neg,
                ..
            } => self.emit_mem_budget_err(
                "E045",
                line,
                "mem.limit budget cannot be negative".to_owned(),
                "Memory limits must be positive byte sizes.",
                "Pass a positive unit literal such as 14<MB>.",
            ),
            Expr::Str { parts, .. } => {
                if let [prpl_syntax::ast::StrPart::Literal(raw)] = parts.as_slice()
                    && prpl_stdlib::parse_mem_size_str(raw).is_none()
                {
                    self.emit_mem_budget_err(
                        "E045",
                        line,
                        format!("invalid mem.limit budget '{raw}'"),
                        "Memory budget strings must be a positive number with B, KB, MB, GB, or TB.",
                        "Use a unit literal like 14<MB> or a valid size like \"64MB\".",
                    );
                }
            }
            Expr::Bool { .. } | Expr::Null { .. } | Expr::List { .. } | Expr::Record { .. } => {
                self.emit_mem_budget_err(
                    "E005",
                    line,
                    "mem.limit budget must be a byte size".to_owned(),
                    "mem.limit expects a byte unit literal (14<MB>), int, or size string.",
                    "Pass a byte budget such as 14<MB>.",
                );
            }
            _ => {}
        }
    }

    fn check_enum_exhaustiveness(&mut self, block: &Block, env: &BTreeMap<String, SoundTy>) {
        // If the block ends with a fallback return statement, remaining variants are handled.
        if matches!(block.stmts.last(), Some(Stmt::Return { .. })) {
            return;
        }
        // Group top-level `if x is Enum.Variant` checks on enum variables.
        let mut handled: BTreeMap<(String, String), (usize, BTreeSet<String>)> = BTreeMap::new();
        for stmt in &block.stmts {
            if let Stmt::If {
                cond,
                else_branch,
                line,
                ..
            } = stmt
            {
                collect_enum_is_arms(cond, else_branch.as_ref(), *line, env, &mut handled);
            }
        }
        for ((var_name, enum_name), (line, seen)) in handled {
            if let Some(all_variants) = self.enums.get(&enum_name) {
                let missing: Vec<&String> = all_variants.difference(&seen).collect();
                if !missing.is_empty() {
                    let miss_list: Vec<&str> = missing.iter().map(|s| s.as_str()).collect();
                    self.diags.push(Diagnostic::error(
                        "E008",
                        self.file,
                        line,
                        format!(
                            "enum '{enum_name}' check on '{var_name}' misses: {}",
                            miss_list.join(", ")
                        ),
                        "Every variant of an enum must be handled.",
                        "Add if ... is branches for the missing enum variants.",
                    ));
                }
            }
        }
    }
}

fn collect_enum_is_arms(
    cond: &Expr,
    else_branch: Option<&ElseBranch>,
    line: usize,
    env: &BTreeMap<String, SoundTy>,
    handled: &mut BTreeMap<(String, String), (usize, BTreeSet<String>)>,
) {
    if let Expr::Is {
        expr,
        target: IsTarget::Named { path, .. },
        ..
    } = cond
        && let Expr::Ident { name: var, .. } = expr.as_ref()
        && let Some(SoundTy::Enum(enum_name)) = env.get(var)
        && path.len() == 2
        && path[0] == *enum_name
    {
        let entry = handled
            .entry((var.clone(), enum_name.clone()))
            .or_insert_with(|| (line, BTreeSet::new()));
        entry.1.insert(path[1].clone());
    }
    if let Some(ElseBranch::ElseIf(inner)) = else_branch
        && let Stmt::If {
            cond: c2,
            else_branch: e2,
            line: l2,
            ..
        } = inner.as_ref()
    {
        collect_enum_is_arms(c2, e2.as_ref(), *l2, env, handled);
    }
}

#[allow(clippy::too_many_lines)]
fn lower_sound_ty_ctx(
    te: &TypeExpr,
    enums: &BTreeMap<String, BTreeSet<String>>,
    records: &BTreeMap<String, SoundRecordDef>,
    tparams: &BTreeSet<String>,
) -> SoundTy {
    match te {
        TypeExpr::Limits { base, lo, hi, .. } => {
            if matches!(
                lower_sound_ty_ctx(base, enums, records, tparams),
                SoundTy::Int(_, _)
            ) {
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
                lower_sound_ty_ctx(base, enums, records, tparams)
            }
        }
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
        TypeExpr::Named { path, args } => {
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
                let full_name = if args.is_empty() {
                    name.to_owned()
                } else {
                    let arg_s: Vec<String> = args
                        .iter()
                        .map(|a| match a {
                            TypeArg::Type(t) => type_expr_short_name(t),
                            TypeArg::Unit(u) => u.clone(),
                            TypeArg::Int(n) => n.to_string(),
                            TypeArg::Float(f) => f.to_string(),
                            TypeArg::Text(s) => format!("\"{s}\""),
                        })
                        .collect();
                    format!("{name}<{}>", arg_s.join(","))
                };
                return SoundTy::Record {
                    name: Some(full_name),
                    fields: rec.fields.clone(),
                    nominal: rec.nominal || rec.has_tparams || !args.is_empty(),
                };
            }
            named_scalar_ty(name, enums)
        }
        _ => SoundTy::Unknown,
    }
}

fn type_expr_short_name(te: &TypeExpr) -> String {
    match te {
        TypeExpr::Named { path, .. } => path.join("."),
        other => format!("{other:?}"),
    }
}

fn infer_list_literal_shape(expr: &Expr) -> Option<Vec<usize>> {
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

fn shape_matches_dims(shape: &ArrayShape, dims: &[usize]) -> bool {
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

fn check_record_literal_compat(
    actual: &SoundTy,
    expected: &SoundTy,
    records: &BTreeMap<String, SoundRecordDef>,
) -> bool {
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

fn describe_sound_ty(ty: &SoundTy) -> String {
    match ty {
        SoundTy::Int(Some(lo), Some(hi)) => format!("int({lo}, {hi})"),
        SoundTy::Int(_, _) => "int".to_owned(),
        SoundTy::Float(u) if !u.is_dimensionless() => format!("float<{}>", u.format_canonical()),
        SoundTy::Float(_) => "float".to_owned(),
        SoundTy::Bool => "bool".to_owned(),
        SoundTy::Text => "text".to_owned(),
        SoundTy::Void => "void".to_owned(),
        SoundTy::Null => "null".to_owned(),
        SoundTy::Data => "Data".to_owned(),
        SoundTy::List(inner) => format!("{}[]", describe_sound_ty(inner)),
        SoundTy::Array(inner, _) => format!("{}[..]", describe_sound_ty(inner)),
        SoundTy::Optional(inner) => format!("{}?", describe_sound_ty(inner)),
        SoundTy::Result(ok, err) => format!("{} or {err}", describe_sound_ty(ok)),
        SoundTy::Record { name, .. } => name.clone().unwrap_or_else(|| "record".to_owned()),
        SoundTy::Enum(name) | SoundTy::Generic(name) => name.clone(),
        SoundTy::MutContainer(kind, inner) => format!("{kind}<{}>", describe_sound_ty(inner)),
        SoundTy::Unknown => "unknown".to_owned(),
    }
}

fn classify_type_mismatch(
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

fn std_module_has_member(module: &str, member: &str) -> bool {
    let members = prpl_stdlib::std_module_members(module);
    if !members.is_empty() {
        return members.iter().any(|m| m.name == member);
    }
    match module {
        "pool" => matches!(member, "new" | "alloc" | "free" | "Pool"),
        _ => true,
    }
}

fn unify_generic(param: &SoundTy, arg: &SoundTy, subst: &mut BTreeMap<String, SoundTy>) {
    if matches!(arg, SoundTy::Unknown) {
        return;
    }
    match param {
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

fn substitute_sound_ty(ty: &SoundTy, subst: &BTreeMap<String, SoundTy>) -> SoundTy {
    if subst.is_empty() {
        return ty.clone();
    }
    match ty {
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

fn named_scalar_ty(name: &str, enums: &BTreeMap<String, BTreeSet<String>>) -> SoundTy {
    match name {
        "int" | "i64" | "i32" | "u64" | "u32" | "usize" => SoundTy::Int(None, None),
        "float" | "f64" | "f32" => SoundTy::Float(UnitDim::default()),
        "text" => SoundTy::Text,
        "bool" => SoundTy::Bool,
        "void" => SoundTy::Void,
        "Data" => SoundTy::Data,
        other if enums.contains_key(other) => SoundTy::Enum(other.to_owned()),
        _ => SoundTy::Unknown,
    }
}
