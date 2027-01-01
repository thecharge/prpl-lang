//! General-purpose unboxed native C11 specialization for statically typed PRPL functions.
//!
//! When `prpl-check` has proven that a function's parameters, return type, and body
//! operate purely on unboxed primitives (`int`, `float`, `bool`, `text`, `list<int>`,
//! `list<text>`) plus native ops (`bits.*`, `text.byte_at`, `text.byte_len`, `fill`,
//! `len`, `div`), this emitter generates a direct `static ... prpl_ufn_<name>(...)`
//! using raw C11 `int64_t`, `double`, `bool`, `prpl_utext_t`, and `prpl_uvec_i64_t`
//! buffers backed by the active PRPL memory engine (`tree`, `slab`, or `heap`) —
//! eliminating all `prpl_val_t` boxing, `pv_clone`, and dynamic method dispatch.

pub(super) mod algo;
pub(super) mod bounds;
pub(super) mod consts;
pub(super) mod lists;
pub(super) use lists::emit_boxed_bridge;
pub(super) mod mutable;
use crate::escape_c_str;
use consts::ModuleConst;
use prpl_check::Ty;
use prpl_pir::visit::{Visitor, walk_expr};
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Unboxed C11 value representation for typed PRPL values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UTy {
    Int,
    Float,
    Bool,
    Text,
    IntList,
    FloatList,
    BoolList,
    TextList,
    Void,
}

impl UTy {
    pub(super) fn from_ty(ty: &Ty) -> Option<Self> {
        match ty {
            Ty::Int => Some(Self::Int),
            Ty::Float => Some(Self::Float),
            Ty::Bool => Some(Self::Bool),
            Ty::Text => Some(Self::Text),
            Ty::Void => Some(Self::Void),
            Ty::List(inner) => match inner.as_ref() {
                Ty::Int => Some(Self::IntList),
                Ty::Float => Some(Self::FloatList),
                Ty::Bool => Some(Self::BoolList),
                Ty::Text => Some(Self::TextList),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) const fn list_accessor(self) -> Option<(Self, &'static str)> {
        match self {
            Self::FloatList => Some((Self::Float, "prpl_uvec_f64_at")),
            Self::IntList => Some((Self::Int, "prpl_uvec_i64_at")),
            Self::BoolList => Some((Self::Bool, "prpl_uvec_bool_at")),
            Self::TextList => Some((Self::Text, "prpl_uvec_text_at")),
            _ => None,
        }
    }

    const fn unary(self, op: UnaryOp) -> Option<Self> {
        match (op, self) {
            (UnaryOp::Neg, Self::Int | Self::Float)
            | (UnaryOp::Not, Self::Bool)
            | (UnaryOp::Complement, Self::Int) => Some(self),
            _ => None,
        }
    }

    pub(super) fn accepts_assignment(self, op: AssignOp, value: Option<Self>) -> bool {
        value == Some(self)
            && match op {
                AssignOp::Set => true,
                AssignOp::Add | AssignOp::Sub | AssignOp::Mul => {
                    matches!(self, Self::Int | Self::Float)
                }
                AssignOp::Div => self == Self::Float,
            }
    }

    pub(super) fn unbox_argument(self, arg_c: &str) -> String {
        algo::unbox_argument(self, arg_c)
    }

    pub(super) const fn c_type(self) -> &'static str {
        match self {
            Self::Int => "int64_t",
            Self::Float => "double",
            Self::Bool => "bool",
            Self::Text => "prpl_utext_t",
            Self::IntList => "prpl_uvec_i64_t",
            Self::FloatList => "prpl_uvec_f64_t",
            Self::BoolList => "prpl_uvec_bool_t",
            Self::TextList => "prpl_uvec_text_t",
            Self::Void => "void",
        }
    }
}

/// Signature of a function eligible for unboxed native C11 specialization.
#[derive(Debug, Clone)]
pub(super) struct UnboxedSig {
    pub(super) params: Vec<(String, UTy)>,
    pub(super) mut_params: Vec<bool>,
    pub(super) ret: UTy,
    pub(super) allocates_locals: bool,
}

impl UnboxedSig {
    pub(super) fn has_mut_params(&self) -> bool {
        self.mut_params.iter().any(|&m| m)
    }

    pub(super) fn is_mut_scalar(&self, idx: usize) -> bool {
        self.mut_params.get(idx) == Some(&true)
            && self
                .params
                .get(idx)
                .is_some_and(|(_, t)| t.list_accessor().is_none())
    }
}

fn candidate_signature(f: &PirFn, overloaded_bases: &BTreeSet<String>) -> Option<UnboxedSig> {
    if f.mut_params.contains(&true) {
        return mutable::candidate(f, overloaded_bases);
    }
    let base = f.name.split('$').next().unwrap_or(&f.name);
    if overloaded_bases.contains(base)
        || f.is_generator
        || f.is_decorator
        || super::requires_call_wrapper(f)
        || lists::has_packed_int_dot(&f.body)
    {
        return None;
    }
    let ret = UTy::from_ty(&f.ret)?;
    if matches!(ret, UTy::FloatList | UTy::BoolList | UTy::TextList) {
        return None;
    }
    let params = f
        .params
        .iter()
        .map(|(n, ty)| {
            UTy::from_ty(ty)
                .filter(|&u| u != UTy::Void)
                .map(|u| (n.clone(), u))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(UnboxedSig {
        mut_params: vec![false; params.len()],
        params,
        ret,
        allocates_locals: false,
    })
}

// The scalar emitter has intrinsic calling conventions. Named user functions
// must use the value dispatcher even when their argument types happen to match.
struct ShadowedCalls<'a>(BTreeSet<&'a str>);

impl Visitor for ShadowedCalls<'_> {
    type Break = ();

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        if let PirExpr::Call { callee, .. } = expr
            && self.0.contains(callee.as_str())
        {
            return Err(());
        }
        walk_expr(self, expr)
    }
}

/// Analyze all functions in `module` and return those eligible for unboxed C11 emission.
pub(super) fn analyze_unboxed_fns(
    module: &PirModule,
    overloaded_bases: &BTreeSet<String>,
    module_consts: &BTreeMap<String, ModuleConst>,
) -> BTreeMap<String, UnboxedSig> {
    let mut shadowed = ShadowedCalls(
        module
            .functions
            .iter()
            .map(|f| f.name.split('$').next().unwrap_or(&f.name))
            .filter(|name| super::helpers::is_known_c11_builtin(name))
            .collect(),
    );
    let mut sigs: BTreeMap<_, _> = module
        .functions
        .iter()
        .filter(|f| shadowed.0.is_empty() || shadowed.block(&f.body).is_ok())
        .filter_map(|f| {
            candidate_signature(f, overloaded_bases).map(|signature| (f.name.clone(), signature))
        })
        .collect();

    // Fixed-point pruning: remove any function whose body uses unsupported constructs
    // or calls a non-unboxed function.
    loop {
        let mut removed = Vec::new();
        let mut alloc_flags = BTreeMap::new();
        for f in &module.functions {
            let Some(sig) = sigs.get(&f.name) else {
                continue;
            };
            let mut env: BTreeMap<String, UTy> = sig.params.iter().cloned().collect();
            let mut allocs = false;
            if mutable::check_fixed(f, sig, &sigs)
                && check_block(&f.body, &mut env, &sigs, module_consts, &mut allocs)
            {
                alloc_flags.insert(f.name.clone(), allocs);
            } else {
                removed.push(f.name.clone());
            }
        }
        if removed.is_empty() {
            for (name, allocs) in alloc_flags {
                if let Some(s) = sigs.get_mut(&name) {
                    s.allocates_locals = allocs;
                }
            }
            break;
        }
        for name in removed {
            sigs.remove(&name);
        }
    }
    sigs
}

pub(super) fn check_block(
    stmts: &[PirStmt],
    env: &mut BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> bool {
    let saved = env.clone();
    for s in stmts {
        if !check_stmt(s, env, sigs, consts, allocs) {
            *env = saved;
            return false;
        }
    }
    *env = saved;
    true
}

fn check_stmt(
    stmt: &PirStmt,
    env: &mut BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> bool {
    match stmt {
        PirStmt::Let {
            name,
            value,
            array: None,
            ..
        } => check_expr(value, env, sigs, consts, allocs)
            .filter(|ty| *ty != UTy::Void || name == "_")
            .is_some_and(|ty| {
                if name != "_" {
                    env.insert(name.clone(), ty);
                }
                true
            }),
        PirStmt::Assign {
            name, op, value, ..
        } => env.get(name).is_some_and(|ty| {
            ty.accepts_assignment(*op, check_expr(value, env, sigs, consts, allocs))
        }),
        PirStmt::AssignTarget {
            target,
            op,
            value,
            guard: None,
            contract: None,
            ..
        } => lists::check_assign_target(target, *op, value, env, sigs, consts, allocs),
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            check_expr(cond, env, sigs, consts, allocs) == Some(UTy::Bool)
                && [then_body, else_body]
                    .iter()
                    .all(|body| check_block(body, env, sigs, consts, allocs))
        }
        PirStmt::ForRange { .. }
        | PirStmt::ForEach { .. }
        | PirStmt::While { .. }
        | PirStmt::Forever { .. } => lists::check_loop_stmt(stmt, env, sigs, consts, allocs),
        PirStmt::Stop | PirStmt::Skip => true,
        PirStmt::Return(opt) => opt
            .as_ref()
            .is_none_or(|e| check_expr(e, env, sigs, consts, allocs).is_some()),
        PirStmt::Print(parts) => lists::check_print_parts(parts, env, sigs, consts, allocs),
        PirStmt::Assert { cond, .. } => {
            check_expr(cond, env, sigs, consts, allocs) == Some(UTy::Bool)
        }
        PirStmt::Expr(e) => check_expr(e, env, sigs, consts, allocs).is_some(),
        PirStmt::Let { array: Some(_), .. }
        | PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::ForRecordList { .. }
        | PirStmt::CapFor { .. }
        | PirStmt::Defer(_)
        | PirStmt::Yield(_)
        | PirStmt::MemLimit { .. }
        | PirStmt::Exit(_) => false,
    }
}

fn is_numeric(ty: UTy) -> bool {
    matches!(ty, UTy::Int | UTy::Float)
}

pub(super) fn check_binary_ty(op: BinOp, lt: UTy, rt: UTy) -> Option<UTy> {
    if lt != rt {
        return None;
    }
    if op == BinOp::Add {
        return matches!(lt, UTy::Int | UTy::Float | UTy::Text).then_some(lt);
    }
    match op {
        BinOp::Sub | BinOp::Mul if is_numeric(lt) => Some(lt),
        BinOp::Div if lt == UTy::Float => Some(UTy::Float),
        BinOp::Rem | BinOp::Bit(_) if lt == UTy::Int => Some(UTy::Int),
        BinOp::Eq | BinOp::Ne if matches!(lt, UTy::Int | UTy::Float | UTy::Bool | UTy::Text) => {
            Some(UTy::Bool)
        }
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge if is_numeric(lt) => Some(UTy::Bool),
        BinOp::And | BinOp::Or if lt == UTy::Bool => Some(UTy::Bool),
        _ => None,
    }
}

pub(super) fn indexed_item(
    base_ty: UTy,
    index: &PirExpr,
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> Option<UTy> {
    let (item, _) = base_ty.list_accessor()?;
    (check_expr(index, env, sigs, consts, allocs) == Some(UTy::Int)).then_some(item)
}

fn leaf_type(
    expr: &PirExpr,
    env: &BTreeMap<String, UTy>,
    consts: &BTreeMap<String, ModuleConst>,
) -> Option<UTy> {
    let lookup = |name: &str| {
        env.get(name)
            .copied()
            .or_else(|| consts.get(name).map(ModuleConst::uty))
    };
    match expr {
        PirExpr::Int(_) => Some(UTy::Int),
        PirExpr::Float(_) => Some(UTy::Float),
        PirExpr::Bool(_) => Some(UTy::Bool),
        PirExpr::Text(_) => Some(UTy::Text),
        PirExpr::Var(name, _) => lookup(name),
        PirExpr::ListLen(name) => lookup(name)?.list_accessor().map(|_| UTy::Int),
        PirExpr::Field { base, field, .. } if field == "len" => {
            let ty = lookup(base)?;
            (ty == UTy::Text || ty.list_accessor().is_some()).then_some(UTy::Int)
        }
        _ => None,
    }
}

pub(super) fn check_expr(
    expr: &PirExpr,
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> Option<UTy> {
    match expr {
        PirExpr::Unary {
            op, expr: inner, ..
        } => check_expr(inner, env, sigs, consts, allocs)?.unary(*op),
        PirExpr::Binary {
            op, left, right, ..
        } => check_binary_ty(
            *op,
            check_expr(left, env, sigs, consts, allocs)?,
            check_expr(right, env, sigs, consts, allocs)?,
        ),
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => lists::check_ternary(cond, then_expr, else_expr, env, sigs, consts, allocs),
        PirExpr::FieldExpr { base, field, .. } if field == "len" => {
            lists::check_len_expr(base, env, sigs, consts, allocs)
        }
        PirExpr::Index { base, index, .. } => {
            let base_ty = check_expr(base, env, sigs, consts, allocs)?;
            indexed_item(base_ty, index, env, sigs, consts, allocs)
        }
        PirExpr::List { items, .. } => lists::check_int_list(items, env, sigs, consts, allocs),
        PirExpr::ForExpr(_, _) => algo::check_for_yield(expr, env, sigs, consts, allocs),
        PirExpr::Call { callee, args, .. } => check_call(callee, args, env, sigs, consts, allocs),
        PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => algo::check_method_call(receiver, method, args, env, sigs, consts, allocs),
        _ => leaf_type(expr, env, consts),
    }
}

fn check_call(
    callee: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> Option<UTy> {
    if let Some(ty) = algo::check_extremum_call(callee, args, env, sigs, consts, allocs) {
        return Some(ty);
    }
    let types = args
        .iter()
        .map(|arg| check_expr(arg, env, sigs, consts, allocs))
        .collect::<Option<Vec<_>>>()?;
    match (callee, types.as_slice()) {
        ("len", [UTy::IntList | UTy::FloatList | UTy::BoolList | UTy::TextList | UTy::Text])
        | ("div", [UTy::Int, UTy::Int])
        | ("int", [UTy::Int | UTy::Float])
        | ("abs", [UTy::Int])
        | ("now_ns", []) => Some(UTy::Int),
        ("float" | "sqrt", [UTy::Int | UTy::Float]) | ("abs", [UTy::Float]) => Some(UTy::Float),
        ("fill", [UTy::Int, UTy::Int]) => {
            *allocs = true;
            Some(UTy::IntList)
        }
        ("fill", [UTy::Int, UTy::Float]) => {
            *allocs = true;
            Some(UTy::FloatList)
        }
        _ => {
            let signature = sigs.get(callee)?;
            let mut_ok = (0..args.len()).all(|i| {
                !signature.mut_params.get(i).copied().unwrap_or(false)
                    || matches!(&args[i], PirExpr::Var(n, _) if env.contains_key(n))
            });
            (mut_ok && signature.params.iter().map(|(_, ty)| ty).eq(types.iter()))
                .then_some(signature.ret)
        }
    }
}

pub(super) fn signature(name: &str, sig: &UnboxedSig, external: bool) -> String {
    let params = if sig.params.is_empty() {
        "void".to_owned()
    } else {
        sig.params
            .iter()
            .enumerate()
            .map(|(idx, (n, t))| {
                if sig.is_mut_scalar(idx) {
                    format!("{} *prpl_up_{n}", t.c_type())
                } else {
                    format!("{} prpl_uv_{n}", t.c_type())
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let storage = if external { "" } else { "static inline " };
    format!("{storage}{} prpl_ufn_{name}({params})", sig.ret.c_type())
}

pub(super) fn emit_native_body(
    out: &mut String,
    f: &PirFn,
    sig: &UnboxedSig,
    all_sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    external: bool,
) {
    let needs_cd = lists::calls_user_fn(&f.body, all_sigs);
    let _ = writeln!(out, "{} {{", signature(&f.name, sig, external));
    if needs_cd {
        let _ = writeln!(out, "    size_t _prpl_cd = prpl_call_enter(1);");
    }
    let mut mut_scalars = Vec::new();
    for (idx, (pname, pty)) in sig.params.iter().enumerate() {
        if sig.is_mut_scalar(idx) {
            let ct = pty.c_type();
            let _ = writeln!(out, "    {ct} prpl_uv_{pname} = *prpl_up_{pname};");
            mut_scalars.push(pname.clone());
        }
        let _ = writeln!(out, "    (void)prpl_uv_{pname};");
    }
    let needs_mark =
        sig.allocates_locals && sig.ret != UTy::Text && sig.ret.list_accessor().is_none();
    if needs_mark {
        let _ = writeln!(out, "    prpl_arena_mark_t _umark = prpl_arena_save();");
    }
    let mut mutated = BTreeSet::new();
    bounds::collect_mutated_vars(&f.body, &mut mutated);
    let (mut const_lens, mut var_bounds) = (BTreeMap::new(), BTreeMap::new());
    consts::seed_const_facts(consts, &f.params, &f.body, &mut const_lens, &mut var_bounds);
    let mut env: BTreeMap<String, UTy> = sig.params.iter().cloned().collect();
    let mut ctx = UEmitCtx {
        sigs: all_sigs,
        module_consts: consts,
        ret: sig.ret,
        has_mark: needs_mark,
        has_cd: needs_cd,
        mut_scalars,
        tmp_id: 0,
        declarations: String::new(),
        mutated,
        const_lens,
        sym_lens: BTreeMap::new(),
        sym_loop_vars: BTreeMap::new(),
        pco_bounds: BTreeMap::new(),
        restrict_vecs: BTreeSet::new(),
        var_bounds,
    };
    let mut body = String::new();
    ctx.emit_block(&mut body, &f.body, &mut env, 1);
    out.push_str(&ctx.declarations);
    out.push_str(&body);
    ctx.emit_epilogue(out, "    ");
    if let Some(expr) = match sig.ret {
        UTy::Int => Some("INT64_C(0)"),
        UTy::Float => Some("0.0"),
        UTy::Bool => Some("false"),
        UTy::Text => Some("prpl_utext_from_cstr(\"\")"),
        UTy::Void | UTy::FloatList | UTy::IntList | UTy::BoolList | UTy::TextList => None,
    } {
        let _ = writeln!(out, "    return {expr};");
    }
    let _ = writeln!(out, "}}");
}

pub(super) struct UEmitCtx<'a> {
    pub(super) declarations: String,
    sigs: &'a BTreeMap<String, UnboxedSig>,
    pub(super) module_consts: &'a BTreeMap<String, ModuleConst>,
    ret: UTy,
    has_mark: bool,
    has_cd: bool,
    mut_scalars: Vec<String>,
    tmp_id: usize,
    mutated: BTreeSet<String>,
    pub(super) const_lens: BTreeMap<String, i64>,
    pub(super) sym_lens: BTreeMap<String, String>,
    pub(super) sym_loop_vars: BTreeMap<String, String>,
    pub(super) pco_bounds: BTreeMap<String, String>,
    pub(super) restrict_vecs: BTreeSet<String>,
    pub(super) var_bounds: BTreeMap<String, (i64, i64)>,
}

impl UEmitCtx<'_> {
    pub(super) fn is_index_proven_in_bounds(&self, base: &PirExpr, index: &PirExpr) -> bool {
        if bounds::index_in_bounds(base, index, &self.const_lens, &self.var_bounds) {
            return true;
        }
        let (PirExpr::Var(bname, _), PirExpr::Var(iname, _)) = (base, index) else {
            return false;
        };
        self.pco_bounds.get(iname).is_some_and(|arr| arr == bname)
            || self
                .sym_lens
                .get(bname)
                .is_some_and(|l| self.sym_loop_vars.get(iname) == Some(l))
    }

    pub(super) fn vec_data_ptr(&self, bname: &str) -> String {
        if self.restrict_vecs.contains(bname) {
            format!("prpl_ud_{bname}")
        } else {
            format!("prpl_uv_{bname}.data")
        }
    }

    pub(super) fn fresh(&mut self, p: &str) -> String {
        self.tmp_id += 1;
        format!("_{p}{}", self.tmp_id)
    }

    fn emit_epilogue(&self, out: &mut String, pad: &str) {
        for name in &self.mut_scalars {
            let _ = writeln!(out, "{pad}*prpl_up_{name} = prpl_uv_{name};");
        }
        if self.has_mark {
            let _ = writeln!(out, "{pad}prpl_arena_rewind(_umark);");
        }
        if self.has_cd {
            let _ = writeln!(out, "{pad}g_prpl_call_depth = _prpl_cd;");
        }
    }

    pub(super) fn emit_block(
        &mut self,
        out: &mut String,
        stmts: &[PirStmt],
        env: &mut BTreeMap<String, UTy>,
        indent: usize,
    ) {
        let saved = env.clone();
        for s in stmts {
            self.emit_stmt(out, s, env, indent);
        }
        *env = saved;
    }

    fn emit_return(
        &mut self,
        out: &mut String,
        pad: &str,
        opt: Option<&PirExpr>,
        env: &BTreeMap<String, UTy>,
    ) {
        let Some(e) = opt else {
            self.emit_epilogue(out, pad);
            let _ = writeln!(out, "{pad}return;");
            return;
        };
        if !self.has_mark
            && self.mut_scalars.is_empty()
            && let PirExpr::Call { callee, args, .. } = e
            && let Some(target_sig) = self.sigs.get(callee.as_str()).cloned()
            && !target_sig.has_mut_params()
            && target_sig.ret == self.ret
            && target_sig.params.len() == args.len()
        {
            let mut tmps = Vec::with_capacity(args.len());
            for (arg, (_, pty)) in args.iter().zip(target_sig.params.iter()) {
                let (ac, _) = self.emit_expr(arg, env);
                let t = self.fresh("utco");
                let _ = writeln!(out, "{pad}{} {t} = {ac};", pty.c_type());
                tmps.push(t);
            }
            if self.has_cd {
                let _ = writeln!(out, "{pad}g_prpl_call_depth = _prpl_cd;");
            }
            let _ = writeln!(
                out,
                "{pad}return prpl_ufn_{}({});",
                crate::emit_val_ext::c_fn_ident(callee),
                tmps.join(", ")
            );
            return;
        }
        let (vc, _) = self.emit_expr(e, env);
        let rv = self.fresh("urv");
        let _ = writeln!(out, "{pad}{} {rv} = {vc};", self.ret.c_type());
        self.emit_epilogue(out, pad);
        let _ = writeln!(out, "{pad}return {rv};");
    }

    pub(super) fn emit_for_range(
        &mut self,
        out: &mut String,
        var: &str,
        (start, end, inclusive): (&PirExpr, &PirExpr, bool),
        body: &[PirStmt],
        env: &mut BTreeMap<String, UTy>,
        indent: usize,
    ) {
        if !inclusive
            && lists::try_emit_fma_for_range(self, out, var, start, end, body, env, indent)
        {
            return;
        }
        let pad = "    ".repeat(indent);
        let (prev_pco, hoisted_ptr) =
            bounds::enter_pco_range(self, out, &pad, var, (start, end, inclusive), body, env);
        let (sc, _) = self.emit_expr(start, env);
        let (ec, _) = self.emit_expr(end, env);
        let head = crate::range::header(&format!("prpl_uv_{var}"), &sc, &ec, inclusive, "");
        let _ = writeln!(out, "{pad}{head}");
        let prev = env.insert(var.to_owned(), UTy::Int);
        let prev_b = if let (Some(lo), Some(hi)) = (
            consts::const_int_expr(start, env, self.module_consts),
            consts::const_int_expr(end, env, self.module_consts),
        ) && lo >= 0
            && (if inclusive { hi >= lo } else { hi > lo })
        {
            self.var_bounds
                .insert(var.to_owned(), (lo, if inclusive { hi } else { hi - 1 }))
        } else {
            self.var_bounds.remove(var)
        };
        let prev_sym = if !inclusive
            && matches!(start, PirExpr::Int(0))
            && let PirExpr::Var(end_var, _) = end
            && !self.mutated.contains(end_var)
        {
            self.sym_loop_vars.insert(var.to_owned(), end_var.clone())
        } else {
            self.sym_loop_vars.remove(var)
        };
        self.emit_block(out, body, env, indent + 1);
        if let Some(p) = prev {
            env.insert(var.to_owned(), p);
        } else {
            env.remove(var);
        }
        let saved = (prev_b, prev_sym, prev_pco);
        bounds::leave_pco_range(self, out, &pad, var, saved, hoisted_ptr);
        let _ = writeln!(out, "{pad}}}");
    }

    fn emit_let(
        &mut self,
        out: &mut String,
        pad: &str,
        name: &str,
        value: &PirExpr,
        env: &mut BTreeMap<String, UTy>,
    ) {
        let (vc, vt) = self.emit_expr(value, env);
        if name == "_" {
            let _ = writeln!(out, "{pad}(void)({vc});");
            return;
        }
        let _ = writeln!(
            out,
            "{pad}{} prpl_uv_{name} = {vc};\n{pad}(void)prpl_uv_{name};",
            vt.c_type()
        );
        env.insert(name.to_owned(), vt);
        if !self.mutated.contains(name) {
            let fill_const = bounds::fill_const_len(value).or_else(|| match value {
                PirExpr::Call { callee, args, .. } if callee == "fill" && args.len() == 2 => {
                    consts::const_int_expr(&args[0], env, self.module_consts).filter(|&n| n > 0)
                }
                _ => None,
            });
            let fixed_length = if let Some(n) = fill_const {
                self.const_lens.insert(name.to_owned(), n);
                true
            } else if let Some(sym) = bounds::fill_sym_len(value)
                && !self.mutated.contains(&sym)
            {
                self.sym_lens.insert(name.to_owned(), sym);
                true
            } else {
                false
            };
            if fixed_length && vt == UTy::IntList {
                // Checked indexing and calls pass the vector itself. Base those
                // accesses on the same restricted pointer as direct indexing.
                let _ = writeln!(
                    out,
                    "{pad}int64_t * restrict prpl_ud_{name} = prpl_uv_{name}.data;\n\
                     {pad}prpl_uv_{name}.data = prpl_ud_{name};"
                );
                self.restrict_vecs.insert(name.to_owned());
            }
            if let Some(b) = bounds::expr_bounds(value, &self.var_bounds) {
                self.var_bounds.insert(name.to_owned(), b);
            }
        }
    }

    fn emit_stmt(
        &mut self,
        out: &mut String,
        stmt: &PirStmt,
        env: &mut BTreeMap<String, UTy>,
        indent: usize,
    ) {
        let pad = "    ".repeat(indent);
        match stmt {
            PirStmt::Let { name, value, .. } => self.emit_let(out, &pad, name, value, env),
            PirStmt::Assign {
                name,
                op,
                value,
                line,
                ..
            } => {
                let (vc, _) = self.emit_expr(value, env);
                let lhs = format!("prpl_uv_{name}");
                let is_int = env.get(name) == Some(&UTy::Int);
                crate::emit_sync::emit_scalar_assignment(out, &pad, &lhs, *op, &vc, is_int, *line);
            }
            PirStmt::AssignTarget {
                target, op, value, ..
            } => lists::emit_index_assignment(self, out, &pad, target, *op, value, env),
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                let (cc, _) = self.emit_expr(cond, env);
                let _ = writeln!(out, "{pad}if ((bool)({cc})) {{");
                self.emit_block(out, then_body, env, indent + 1);
                if !else_body.is_empty() {
                    let _ = writeln!(out, "{pad}}} else {{");
                    self.emit_block(out, else_body, env, indent + 1);
                }
                let _ = writeln!(out, "{pad}}}");
            }
            PirStmt::ForRange { .. }
            | PirStmt::ForEach { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. } => lists::emit_loop_stmt(self, out, &pad, stmt, env, indent),
            PirStmt::Stop => drop(writeln!(out, "{pad}break;")),
            PirStmt::Skip => drop(writeln!(out, "{pad}continue;")),
            PirStmt::Return(opt) => self.emit_return(out, &pad, opt.as_ref(), env),
            PirStmt::Print(parts) => lists::emit_print_stmt(self, out, &pad, parts, env),
            PirStmt::Assert {
                cond,
                message,
                line,
            } => {
                let (cc, _) = self.emit_expr(cond, env);
                let esc = escape_c_str(assert_msg(message));
                let _ = writeln!(
                    out,
                    "{pad}if (!(bool)({cc})) prpl_fault(PRPL_CODE_F001, \"{esc}\", {line});"
                );
            }
            PirStmt::Expr(e) => {
                let (vc, _) = self.emit_expr(e, env);
                let _ = writeln!(out, "{pad}(void)({vc});");
            }
            PirStmt::LetPattern { .. }
            | PirStmt::LoadCsv { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::MemLimit { .. }
            | PirStmt::Exit(_) => {}
        }
    }

    fn emit_binary_expr(
        &mut self,
        op: BinOp,
        left: &PirExpr,
        right: &PirExpr,
        line: usize,
        env: &BTreeMap<String, UTy>,
    ) -> (String, UTy) {
        lists::emit_binary_expr(self, op, left, right, line, env)
    }

    fn emit_call_expr(
        &mut self,
        callee: &str,
        args: &[PirExpr],
        env: &BTreeMap<String, UTy>,
        line: usize,
    ) -> (String, UTy) {
        if let Some(res) = algo::emit_extremum_call(self, callee, args, env) {
            return res;
        }
        let cargs: Vec<(String, UTy)> = args.iter().map(|a| self.emit_expr(a, env)).collect();
        if let Some(res) = algo::emit_builtin_call(callee, args, &cargs, &self.var_bounds, line) {
            return res;
        }
        let sig = self.sigs.get(callee);
        let ret = sig.map_or(UTy::Int, |s| s.ret);
        let joined = cargs
            .into_iter()
            .enumerate()
            .map(|(i, (c, _))| {
                if sig.is_some_and(|s| s.is_mut_scalar(i)) {
                    format!("&{c}")
                } else {
                    c
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        (format!("prpl_ufn_{callee}({joined})"), ret)
    }

    pub(super) fn emit_expr(
        &mut self,
        expr: &PirExpr,
        env: &BTreeMap<String, UTy>,
    ) -> (String, UTy) {
        if let Some(leaf) = algo::emit_leaf_expr(expr, env, self.module_consts) {
            return leaf;
        }
        match expr {
            PirExpr::Unary {
                op,
                expr: inner,
                line,
            } => {
                let (ic, it) = self.emit_expr(inner, env);
                (lists::unary_code(*op, &ic, it, *line), it)
            }
            PirExpr::Binary {
                op,
                left,
                right,
                line,
                ..
            } => self.emit_binary_expr(*op, left, right, *line, env),
            PirExpr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let (cc, _) = self.emit_expr(cond, env);
                let (tc, tt) = self.emit_expr(then_expr, env);
                let (ec, _) = self.emit_expr(else_expr, env);
                (format!("((bool)({cc}) ? ({tc}) : ({ec}))"), tt)
            }
            PirExpr::FieldExpr { base, field, .. } if field == "len" => {
                let (oc, ot) = self.emit_expr(base, env);
                lists::emit_len_code(&oc, ot)
            }
            PirExpr::Index {
                base, index, line, ..
            } => lists::emit_index_expr(self, base, index, *line, env),
            PirExpr::List { items, .. } => lists::emit_int_list(self, items, env),
            PirExpr::ForExpr(_, _) => algo::emit_for_yield(self, expr, env),
            PirExpr::Call {
                callee, args, line, ..
            } => self.emit_call_expr(callee, args, env, *line),
            PirExpr::MethodCall {
                receiver,
                method,
                args,
                ..
            } => algo::emit_method_expr(self, receiver, method, args, env),
            _ => ("INT64_C(0)".to_owned(), UTy::Int),
        }
    }
}

#[cfg(test)]
mod alpha86_tests;
#[cfg(test)]
mod unboxed_tests;

fn assert_msg(expr: &PirExpr) -> &str {
    match expr {
        PirExpr::Text(s) => s.as_str(),
        PirExpr::Int(_)
        | PirExpr::Word { .. }
        | PirExpr::Float(_)
        | PirExpr::Decimal(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Format(_)
        | PirExpr::Var(_, _)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::Ternary { .. }
        | PirExpr::Range { .. }
        | PirExpr::Field { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::ListLen(_)
        | PirExpr::Unary { .. }
        | PirExpr::Binary { .. }
        | PirExpr::Call { .. }
        | PirExpr::MethodCall { .. }
        | PirExpr::IndirectCall { .. }
        | PirExpr::Index { .. }
        | PirExpr::Slice { .. }
        | PirExpr::As { .. }
        | PirExpr::Quantity { .. }
        | PirExpr::CheckRange { .. }
        | PirExpr::Is { .. }
        | PirExpr::OrElse { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::Spread(_)
        | PirExpr::ForExpr(_, _) => "assertion failed",
    }
}
