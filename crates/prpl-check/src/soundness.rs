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
    if is_mut {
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
        (SoundTy::List(a), SoundTy::List(e)) => is_type_compatible(a, e, false),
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
            if *anom || *enom {
                return an == en && af == ef;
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

struct SoundnessCtx<'a> {
    file: &'a str,
    enums: BTreeMap<String, BTreeSet<String>>,
    fn_sigs: BTreeMap<String, Vec<SoundFnSig>>,
    diags: Vec<Diagnostic>,
}

impl<'a> SoundnessCtx<'a> {
    fn new(program: &Program, file: &'a str) -> Self {
        let mut enums = BTreeMap::new();
        let mut fn_sigs: BTreeMap<String, Vec<SoundFnSig>> = BTreeMap::new();
        for item in &program.items {
            let inner = match item {
                Item::Export { item, .. } => item.as_ref(),
                other => other,
            };
            if let Item::EnumDecl(ed) = inner {
                enums.insert(
                    ed.name.clone(),
                    ed.variants.iter().map(|v| v.name.clone()).collect(),
                );
            } else if let Item::FnDecl(fd) = inner {
                let params = fd
                    .params
                    .iter()
                    .map(|p| (p.is_mut, lower_sound_ty(&p.ty, &enums)))
                    .collect();
                let ret = fd.ret.as_ref().map_or(SoundTy::Void, |r| {
                    let ok = lower_sound_ty(&r.ok_ty, &enums);
                    if let Some(err) = &r.err_ty {
                        SoundTy::Result(Box::new(ok), format!("{err:?}"))
                    } else {
                        ok
                    }
                });
                fn_sigs
                    .entry(fd.name.clone())
                    .or_default()
                    .push((params, ret));
            }
        }
        Self {
            file,
            enums,
            fn_sigs,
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
        let mut env = BTreeMap::new();
        for p in &fd.params {
            if let Pattern::Ident(name) = &p.pat {
                env.insert(name.clone(), lower_sound_ty(&p.ty, &self.enums));
            }
        }
        self.check_block(&fd.body, &mut env, false, None);
        self.check_enum_exhaustiveness(&fd.body, &env);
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
            Stmt::Return { value: Some(v), .. }
            | Stmt::Exit {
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
        env: &BTreeMap<String, SoundTy>,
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
        let declared = ty.map(|t| lower_sound_ty(t, &self.enums));
        if let Some(exp) = &declared {
            if matches!(actual, SoundTy::Result(_, _)) && !matches!(exp, SoundTy::Result(_, _)) {
                self.diags.push(Diagnostic::error(
                    "E006",
                    self.file,
                    line,
                    "fallible result used without or or is",
                    "A T or E value must be handled before use.",
                    "Handle the error with or return, or default, or if x is.",
                ));
            } else if !is_type_compatible(&actual, exp, is_mut) {
                self.diags.push(Diagnostic::error(
                    "E005",
                    self.file,
                    line,
                    "type or variance mismatch in let binding",
                    "The value does not satisfy the declared type or mut invariance.",
                    "Convert the value explicitly or match the exact mutable type.",
                ));
            }
        }
        if let Pattern::Ident(name) = pat {
            env.insert(name.clone(), declared.unwrap_or(actual));
        }
    }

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
            Expr::Str { .. } => SoundTy::Text,
            Expr::Ident { name, .. } => env.get(name).cloned().unwrap_or(SoundTy::Unknown),
            Expr::As { expr, ty, .. } => {
                let _ = self.infer_expr(expr, env, allow_any, cap_outer);
                SoundTy::Result(
                    Box::new(lower_sound_ty(ty, &self.enums)),
                    "ValidationError".to_owned(),
                )
            }
            Expr::Or { left, .. } => match self.infer_expr(left, env, allow_any, cap_outer) {
                SoundTy::Result(ok, _) | SoundTy::Optional(ok) => *ok,
                other => other,
            },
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
                    let _ = self.infer_expr(iter, env, allow_any, cap_outer);
                    if let Pattern::Ident(name) = pat {
                        inner_env.insert(name.clone(), SoundTy::Unknown);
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
                SoundTy::Void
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
        if matches!(lt, SoundTy::Optional(_)) || matches!(rt, SoundTy::Optional(_)) {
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
        if let Some(sigs) = self.fn_sigs.get(name).cloned()
            && let Some((params, ret)) = sigs.first()
        {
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
                        format!("cap loop cannot pass outer '{aname}' as mut"),
                        "Concurrent cap iterations cannot pass outside bindings as mut.",
                        "Copy the value or collect results with yield.",
                    ));
                }
                if !is_type_compatible(arg_ty, exp_ty, *is_mut) {
                    self.diags.push(Diagnostic::error(
                        "E005",
                        self.file,
                        line,
                        format!("argument type mismatch in call to '{name}'"),
                        "Value violates parameter type, Data boundary, or mut invariance.",
                        "Pass a value matching the parameter type.",
                    ));
                }
            }
            return ret.clone();
        }
        SoundTy::Unknown
    }

    fn check_enum_exhaustiveness(&mut self, block: &Block, env: &BTreeMap<String, SoundTy>) {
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

fn lower_sound_ty(te: &TypeExpr, enums: &BTreeMap<String, BTreeSet<String>>) -> SoundTy {
    match te {
        TypeExpr::Limits { base, lo, hi, .. } => {
            if matches!(lower_sound_ty(base, enums), SoundTy::Int(_, _)) {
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
                lower_sound_ty(base, enums)
            }
        }
        TypeExpr::Optional(inner) => SoundTy::Optional(Box::new(lower_sound_ty(inner, enums))),
        TypeExpr::List(inner) => SoundTy::List(Box::new(lower_sound_ty(inner, enums))),
        TypeExpr::Array { elem, dims } => {
            let sdims = dims
                .iter()
                .map(|d| match d {
                    prpl_syntax::ast::ArrayDim::Fixed(n) => ShapeDim::Fixed(*n),
                    prpl_syntax::ast::ArrayDim::Named(s) => ShapeDim::Named(s.clone()),
                })
                .collect();
            SoundTy::Array(
                Box::new(lower_sound_ty(elem, enums)),
                ArrayShape { dims: sdims },
            )
        }
        TypeExpr::Record(fields) => {
            let map = fields
                .iter()
                .map(|f| (f.name.clone(), lower_sound_ty(&f.ty, enums)))
                .collect();
            SoundTy::Record {
                name: None,
                fields: map,
                nominal: false,
            }
        }
        TypeExpr::Named { path, args } => {
            let name = path.last().map_or("", String::as_str);
            if matches!(name, "Ring" | "Board" | "Map" | "Set" | "Buf")
                && let Some(TypeArg::Type(t)) = args.first()
            {
                return SoundTy::MutContainer(name.to_owned(), Box::new(lower_sound_ty(t, enums)));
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
            named_scalar_ty(name, enums)
        }
        _ => SoundTy::Unknown,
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
