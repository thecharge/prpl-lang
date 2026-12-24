//! General-purpose unboxed native C11 specialization for statically typed PRPL functions.
//!
//! When `prpl-check` has proven that a function's parameters, return type, and body
//! operate purely on unboxed primitives (`int`, `float`, `bool`, `text`, `list<int>`,
//! `list<text>`) plus native ops (`bits.*`, `text.byte_at`, `text.byte_len`, `fill`,
//! `len`, `div`), this emitter generates a direct `static ... prpl_ufn_<name>(...)`
//! using raw C11 `int64_t`, `double`, `bool`, `prpl_utext_t`, and `prpl_uvec_i64_t`
//! buffers backed by the active PRPL memory engine (`tree`, `slab`, or `heap`) —
//! eliminating all `prpl_val_t` boxing, `pv_clone`, and dynamic method dispatch.

pub(super) mod lists;
pub(super) use lists::emit_boxed_bridge;
pub(super) mod mutable;
use crate::escape_c_str;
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
            (UnaryOp::Neg, Self::Int | Self::Float) | (UnaryOp::Not, Self::Bool) => Some(self),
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
        match self {
            UTy::Int => format!("({arg_c}.tag == PV_INT ? {arg_c}.as.i : 0)"),
            UTy::Float => {
                format!("({arg_c}.tag == PV_FLOAT ? {arg_c}.as.f : (double){arg_c}.as.i)")
            }
            UTy::Bool => format!("pv_truthy({arg_c})"),
            UTy::Text => format!("pv_text_view({arg_c})"),
            UTy::IntList => format!("prpl_uvec_i64_from_pv({arg_c})"),
            UTy::FloatList => format!("prpl_uvec_f64_from_pv({arg_c})"),
            UTy::BoolList => format!("prpl_uvec_bool_from_pv({arg_c})"),
            UTy::TextList => format!("prpl_uvec_text_from_pv({arg_c})"),
            UTy::Void => "0".to_owned(),
        }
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
        self.mut_params.get(idx).copied().unwrap_or(false)
            && self
                .params
                .get(idx)
                .is_some_and(|(_, ty)| ty.list_accessor().is_none())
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
        .map(|(name, ty)| {
            let ty = UTy::from_ty(ty)?;
            (ty != UTy::Void).then(|| (name.clone(), ty))
        })
        .collect::<Option<Vec<_>>>()?;
    let mut_params = vec![false; params.len()];
    Some(UnboxedSig {
        params,
        mut_params,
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
                && check_block(&f.body, &mut env, &sigs, &mut allocs)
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
    allocs: &mut bool,
) -> bool {
    let saved = env.clone();
    for s in stmts {
        if !check_stmt(s, env, sigs, allocs) {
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
    allocs: &mut bool,
) -> bool {
    match stmt {
        PirStmt::Let {
            name,
            value,
            array: None,
            ..
        } => check_expr(value, env, sigs, allocs)
            .filter(|ty| *ty != UTy::Void)
            .is_some_and(|ty| {
                env.insert(name.clone(), ty);
                true
            }),
        PirStmt::Assign {
            name, op, value, ..
        } => env
            .get(name)
            .is_some_and(|ty| ty.accepts_assignment(*op, check_expr(value, env, sigs, allocs))),
        PirStmt::AssignTarget {
            target,
            op,
            value,
            guard: None,
            contract: None,
            ..
        } => lists::check_assign_target(target, *op, value, env, sigs, allocs),
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            check_expr(cond, env, sigs, allocs) == Some(UTy::Bool)
                && [then_body, else_body]
                    .iter()
                    .all(|body| check_block(body, env, sigs, allocs))
        }
        PirStmt::ForRange { .. }
        | PirStmt::ForEach { .. }
        | PirStmt::While { .. }
        | PirStmt::Forever { .. } => lists::check_loop_stmt(stmt, env, sigs, allocs),
        PirStmt::Stop | PirStmt::Skip => true,
        PirStmt::Return(opt) => opt
            .as_ref()
            .is_none_or(|e| check_expr(e, env, sigs, allocs).is_some()),
        PirStmt::Print(parts) => lists::check_print_parts(parts, env, sigs, allocs),
        PirStmt::Assert { cond, .. } => check_expr(cond, env, sigs, allocs) == Some(UTy::Bool),
        PirStmt::Expr(e) => check_expr(e, env, sigs, allocs).is_some(),
        _ => false,
    }
}

fn is_numeric(ty: UTy) -> bool {
    matches!(ty, UTy::Int | UTy::Float)
}

fn is_addable(ty: UTy) -> bool {
    matches!(ty, UTy::Int | UTy::Float | UTy::Text)
}

fn is_eq_scalar(ty: UTy) -> bool {
    matches!(ty, UTy::Int | UTy::Float | UTy::Bool | UTy::Text)
}

pub(super) fn check_binary_ty(op: BinOp, lt: UTy, rt: UTy) -> Option<UTy> {
    if lt != rt {
        return None;
    }
    if op == BinOp::Add {
        return is_addable(lt).then_some(lt);
    }
    match op {
        BinOp::Sub | BinOp::Mul if is_numeric(lt) => Some(lt),
        BinOp::Div if lt == UTy::Float => Some(UTy::Float),
        BinOp::Rem if lt == UTy::Int => Some(UTy::Int),
        BinOp::Eq | BinOp::Ne if is_eq_scalar(lt) => Some(UTy::Bool),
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
    allocs: &mut bool,
) -> Option<UTy> {
    let (item, _) = base_ty.list_accessor()?;
    (check_expr(index, env, sigs, allocs) == Some(UTy::Int)).then_some(item)
}

fn leaf_type(expr: &PirExpr, env: &BTreeMap<String, UTy>) -> Option<UTy> {
    match expr {
        PirExpr::Int(_) => Some(UTy::Int),
        PirExpr::Float(_) => Some(UTy::Float),
        PirExpr::Bool(_) => Some(UTy::Bool),
        PirExpr::Text(_) => Some(UTy::Text),
        PirExpr::Var(name, _) => env.get(name).copied(),
        PirExpr::ListLen(name) => env.get(name)?.list_accessor().map(|_| UTy::Int),
        PirExpr::Field { base, field, .. } if field == "len" => {
            let ty = *env.get(base)?;
            (ty == UTy::Text || ty.list_accessor().is_some()).then_some(UTy::Int)
        }
        _ => None,
    }
}

pub(super) fn check_expr(
    expr: &PirExpr,
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    allocs: &mut bool,
) -> Option<UTy> {
    match expr {
        PirExpr::Unary {
            op, expr: inner, ..
        } => check_expr(inner, env, sigs, allocs)?.unary(*op),
        PirExpr::Binary {
            op, left, right, ..
        } => check_binary_ty(
            *op,
            check_expr(left, env, sigs, allocs)?,
            check_expr(right, env, sigs, allocs)?,
        ),
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => lists::check_ternary(cond, then_expr, else_expr, env, sigs, allocs),
        PirExpr::FieldExpr { base, field, .. } if field == "len" => {
            lists::check_len_expr(base, env, sigs, allocs)
        }
        PirExpr::Index { base, index, .. } => {
            let base_ty = check_expr(base, env, sigs, allocs)?;
            indexed_item(base_ty, index, env, sigs, allocs)
        }
        PirExpr::List { items, .. } => lists::check_int_list(items, env, sigs, allocs),
        PirExpr::Call { callee, args, .. } => check_call(callee, args, env, sigs, allocs),
        PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => check_method_call(receiver, method, args, env, sigs, allocs),
        _ => leaf_type(expr, env),
    }
}

fn check_call(
    callee: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    allocs: &mut bool,
) -> Option<UTy> {
    let types = args
        .iter()
        .map(|arg| check_expr(arg, env, sigs, allocs))
        .collect::<Option<Vec<_>>>()?;
    match (callee, types.as_slice()) {
        ("len", [UTy::IntList | UTy::FloatList | UTy::BoolList | UTy::TextList | UTy::Text])
        | ("div", [UTy::Int, UTy::Int])
        | ("int", [UTy::Int | UTy::Float])
        | ("abs", [UTy::Int]) => Some(UTy::Int),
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
            let mut_ok = (0..args.len())
                .all(|i| !signature.is_mut_scalar(i) || matches!(args[i], PirExpr::Var(..)));
            (mut_ok && signature.params.iter().map(|(_, ty)| ty).eq(types.iter()))
                .then_some(signature.ret)
        }
    }
}

fn check_method_call(
    receiver: &PirExpr,
    method: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    allocs: &mut bool,
) -> Option<UTy> {
    let PirExpr::Var(mod_name, _) = receiver else {
        return None;
    };
    let mut arg_tys = Vec::with_capacity(args.len());
    for a in args {
        arg_tys.push(check_expr(a, env, sigs, allocs)?);
    }
    match (mod_name.as_str(), method) {
        ("text", "byte_len") if arg_tys == [UTy::Text] => Some(UTy::Int),
        ("text", "byte_at") if arg_tys == [UTy::Text, UTy::Int] => Some(UTy::Int),
        ("text", "slice") if arg_tys == [UTy::Text, UTy::Int, UTy::Int] => {
            *allocs = true;
            Some(UTy::Text)
        }
        ("bits", "and" | "or" | "xor" | "shl" | "shr" | "wrap_add" | "wrap_sub" | "wrap_mul")
            if arg_tys == [UTy::Int, UTy::Int] =>
        {
            Some(UTy::Int)
        }
        ("bits", "not") if arg_tys == [UTy::Int] => Some(UTy::Int),
        _ => None,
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
    let storage = if external { "" } else { "static " };
    format!("{storage}{} prpl_ufn_{name}({params})", sig.ret.c_type())
}

pub(super) fn emit_native_body(
    out: &mut String,
    f: &PirFn,
    sig: &UnboxedSig,
    all_sigs: &BTreeMap<String, UnboxedSig>,
    external: bool,
) {
    let _ = writeln!(out, "{} {{", signature(&f.name, sig, external));
    let _ = writeln!(out, "    size_t _prpl_cd = prpl_call_enter(1);");
    let mut mut_scalars = Vec::new();
    for (idx, (pname, pty)) in sig.params.iter().enumerate() {
        if sig.is_mut_scalar(idx) {
            let _ = writeln!(
                out,
                "    {} prpl_uv_{pname} = *prpl_up_{pname};",
                pty.c_type()
            );
            mut_scalars.push(pname.clone());
        }
        let _ = writeln!(out, "    (void)prpl_uv_{pname};");
    }
    if sig.allocates_locals {
        let _ = writeln!(out, "    prpl_arena_mark_t _umark = prpl_arena_save();");
    }
    let mut env: BTreeMap<String, UTy> = sig.params.iter().cloned().collect();
    let mut ctx = UEmitCtx {
        sigs: all_sigs,
        ret: sig.ret,
        has_mark: sig.allocates_locals,
        mut_scalars,
        tmp_id: 0,
        declarations: String::new(),
    };
    let mut body = String::new();
    ctx.emit_block(&mut body, &f.body, &mut env, 1);
    out.push_str(&ctx.declarations);
    out.push_str(&body);
    ctx.emit_writebacks(out, "    ");
    if sig.allocates_locals {
        let _ = writeln!(out, "    prpl_arena_rewind(_umark);");
    }
    let _ = writeln!(out, "    g_prpl_call_depth = _prpl_cd;");
    match sig.ret {
        UTy::Int => {
            let _ = writeln!(out, "    return INT64_C(0);");
        }
        UTy::Float => {
            let _ = writeln!(out, "    return 0.0;");
        }
        UTy::Bool => {
            let _ = writeln!(out, "    return false;");
        }
        UTy::Text => {
            let _ = writeln!(out, "    return prpl_utext_from_cstr(\"\");");
        }
        UTy::Void | UTy::FloatList | UTy::IntList | UTy::BoolList | UTy::TextList => {}
    }
    let _ = writeln!(out, "}}");
}

pub(super) struct UEmitCtx<'a> {
    pub(super) declarations: String,
    sigs: &'a BTreeMap<String, UnboxedSig>,
    ret: UTy,
    has_mark: bool,
    mut_scalars: Vec<String>,
    tmp_id: usize,
}

impl UEmitCtx<'_> {
    pub(super) fn fresh(&mut self, p: &str) -> String {
        self.tmp_id += 1;
        format!("_{p}{}", self.tmp_id)
    }

    fn emit_writebacks(&self, out: &mut String, pad: &str) {
        for name in &self.mut_scalars {
            let _ = writeln!(out, "{pad}*prpl_up_{name} = prpl_uv_{name};");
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
            self.emit_writebacks(out, pad);
            if self.has_mark {
                let _ = writeln!(out, "{pad}prpl_arena_rewind(_umark);");
            }
            let _ = writeln!(out, "{pad}g_prpl_call_depth = _prpl_cd;");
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
            let _ = writeln!(out, "{pad}g_prpl_call_depth = _prpl_cd;");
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
        self.emit_writebacks(out, pad);
        if self.has_mark {
            let _ = writeln!(out, "{pad}prpl_arena_rewind(_umark);");
        }
        let _ = writeln!(out, "{pad}g_prpl_call_depth = _prpl_cd;");
        let _ = writeln!(out, "{pad}return {rv};");
    }

    fn emit_for_range(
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
        let (sc, _) = self.emit_expr(start, env);
        let (ec, _) = self.emit_expr(end, env);
        let head = crate::range::header(&format!("prpl_uv_{var}"), &sc, &ec, inclusive, "");
        let _ = writeln!(out, "{pad}{head}");
        let prev = env.insert(var.to_owned(), UTy::Int);
        self.emit_block(out, body, env, indent + 1);
        if let Some(p) = prev {
            env.insert(var.to_owned(), p);
        } else {
            env.remove(var);
        }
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
        let _ = writeln!(
            out,
            "{pad}{} prpl_uv_{name} = {vc};\n{pad}(void)prpl_uv_{name};",
            vt.c_type()
        );
        env.insert(name.to_owned(), vt);
    }

    fn emit_loop_stmt(
        &mut self,
        out: &mut String,
        pad: &str,
        stmt: &PirStmt,
        env: &mut BTreeMap<String, UTy>,
        indent: usize,
    ) {
        match stmt {
            PirStmt::ForRange {
                var,
                start,
                end,
                inclusive,
                body,
            } => self.emit_for_range(out, var, (start, end, *inclusive), body, env, indent),
            PirStmt::ForEach {
                pat_names,
                iter,
                body,
                cap: None,
            } => {
                if let [var] = pat_names.as_slice() {
                    lists::emit_for_each(self, out, var, iter, body, env, indent);
                }
            }
            PirStmt::While { cond, body } => {
                let (cc, _) = self.emit_expr(cond, env);
                let _ = writeln!(out, "{pad}while ((bool)({cc})) {{");
                self.emit_block(out, body, env, indent + 1);
                let _ = writeln!(out, "{pad}}}");
            }
            PirStmt::Forever { body } => {
                let _ = writeln!(out, "{pad}for (;;) {{");
                self.emit_block(out, body, env, indent + 1);
                let _ = writeln!(out, "{pad}}}");
            }
            _ => {}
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
                crate::emit_sync::emit_scalar_assignment(
                    out,
                    &pad,
                    &format!("prpl_uv_{name}"),
                    *op,
                    &vc,
                    env.get(name) == Some(&UTy::Int),
                    *line,
                );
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
            | PirStmt::Forever { .. } => self.emit_loop_stmt(out, &pad, stmt, env, indent),
            PirStmt::Stop => {
                let _ = writeln!(out, "{pad}break;");
            }
            PirStmt::Skip => {
                let _ = writeln!(out, "{pad}continue;");
            }
            PirStmt::Return(opt) => self.emit_return(out, &pad, opt.as_ref(), env),
            PirStmt::Print(parts) => lists::emit_print_stmt(self, out, &pad, parts, env),
            PirStmt::Assert {
                cond,
                message,
                line,
            } => {
                let (cc, _) = self.emit_expr(cond, env);
                let msg = match message {
                    PirExpr::Text(s) => s.as_str(),
                    _ => "assertion failed",
                };
                let esc = escape_c_str(msg);
                let _ = writeln!(
                    out,
                    "{pad}if (!(bool)({cc})) prpl_fault(PRPL_CODE_F001, \"{esc}\", {line});"
                );
            }
            PirStmt::Expr(e) => {
                let (vc, _) = self.emit_expr(e, env);
                let _ = writeln!(out, "{pad}(void)({vc});");
            }
            _ => {}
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
        let cargs: Vec<(String, UTy)> = args.iter().map(|a| self.emit_expr(a, env)).collect();
        match callee {
            "len" if cargs[0].1 == UTy::Text => (
                format!("((int64_t)prpl_utf8_len(({}).ptr))", cargs[0].0),
                UTy::Int,
            ),
            "len" => (format!("({}).len", cargs[0].0), UTy::Int),
            "div" => (
                format!("prpl_div_i64({}, {}, {line})", cargs[0].0, cargs[1].0),
                UTy::Int,
            ),
            "int" => (format!("((int64_t)({}))", cargs[0].0), UTy::Int),
            "float" => (format!("((double)({}))", cargs[0].0), UTy::Float),
            "sqrt" => (format!("sqrt((double)({}))", cargs[0].0), UTy::Float),
            "abs" => {
                if cargs[0].1 == UTy::Float {
                    (format!("fabs({})", cargs[0].0), UTy::Float)
                } else {
                    (format!("llabs({})", cargs[0].0), UTy::Int)
                }
            }
            "fill" if cargs[1].1 == UTy::Float => (
                format!("prpl_uvec_f64_fill({}, {})", cargs[0].0, cargs[1].0),
                UTy::FloatList,
            ),
            "fill" => (
                format!("prpl_uvec_i64_fill({}, {})", cargs[0].0, cargs[1].0),
                UTy::IntList,
            ),
            other => {
                let sig = self.sigs.get(other);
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
                (format!("prpl_ufn_{other}({joined})"), ret)
            }
        }
    }

    fn unary_code(op: UnaryOp, ic: &str, it: UTy, line: usize) -> String {
        match op {
            UnaryOp::Neg if it == UTy::Int => format!("prpl_neg_i64({ic}, {line})"),
            UnaryOp::Neg => format!("(-({ic}))"),
            UnaryOp::Not => format!("(!({ic}))"),
            UnaryOp::Complement => format!("prpl_pattern(~(uint64_t)({ic}))"),
        }
    }

    fn emit_len_code(code: &str, ty: UTy) -> (String, UTy) {
        if ty == UTy::Text {
            (format!("((int64_t)prpl_utf8_len(({code}).ptr))"), UTy::Int)
        } else {
            (format!("({code}).len"), UTy::Int)
        }
    }

    fn emit_leaf_expr(expr: &PirExpr, env: &BTreeMap<String, UTy>) -> Option<(String, UTy)> {
        match expr {
            PirExpr::Int(n) => Some((crate::emit_val_ext::integer_literal(*n), UTy::Int)),
            PirExpr::Float(f) => Some((format!("{f:?}"), UTy::Float)),
            PirExpr::Bool(b) => Some((b.to_string(), UTy::Bool)),
            PirExpr::ListLen(name) => Some((format!("prpl_uv_{name}.len"), UTy::Int)),
            PirExpr::Text(s) => Some((
                format!("((prpl_utext_t){{\"{}\", {}}})", escape_c_str(s), s.len()),
                UTy::Text,
            )),
            PirExpr::Var(name, _) => Some((
                format!("prpl_uv_{name}"),
                env.get(name).copied().unwrap_or(UTy::Int),
            )),
            PirExpr::Field { base, field, .. } if field == "len" => {
                let ty = env.get(base).copied().unwrap_or(UTy::IntList);
                Some(Self::emit_len_code(&format!("prpl_uv_{base}"), ty))
            }
            _ => None,
        }
    }

    pub(super) fn emit_expr(
        &mut self,
        expr: &PirExpr,
        env: &BTreeMap<String, UTy>,
    ) -> (String, UTy) {
        if let Some(leaf) = Self::emit_leaf_expr(expr, env) {
            return leaf;
        }
        match expr {
            PirExpr::Unary {
                op,
                expr: inner,
                line,
            } => {
                let (ic, it) = self.emit_expr(inner, env);
                (Self::unary_code(*op, &ic, it, *line), it)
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
                Self::emit_len_code(&oc, ot)
            }
            PirExpr::Index {
                base, index, line, ..
            } => {
                let (bc, bt) = self.emit_expr(base, env);
                let (ic, _) = self.emit_expr(index, env);
                let (et, get) = bt
                    .list_accessor()
                    .expect("unboxed index has a checked list type");
                (format!("{get}({bc}, {ic}, {line})"), et)
            }
            PirExpr::List { items, .. } => lists::emit_int_list(self, items, env),
            PirExpr::Call {
                callee, args, line, ..
            } => self.emit_call_expr(callee, args, env, *line),
            PirExpr::MethodCall {
                receiver,
                method,
                args,
                ..
            } => lists::emit_method_expr(self, receiver, method, args, env),
            _ => ("INT64_C(0)".to_owned(), UTy::Int),
        }
    }
}

#[cfg(test)]
mod unboxed_tests;
