//! General-purpose unboxed native C11 specialization for statically typed PRPL functions.
//!
//! When `prpl-check` has proven that a function's parameters, return type, and body
//! operate purely on unboxed primitives (`int`, `float`, `bool`, `text`, `list<int>`,
//! `list<text>`) plus native ops (`bits.*`, `text.byte_at`, `text.byte_len`, `fill`,
//! `len`, `div`), this emitter generates a direct `static ... prpl_ufn_<name>(...)`
//! using raw C11 `int64_t`, `double`, `bool`, `prpl_utext_t`, and `prpl_uvec_i64_t`
//! buffers backed by the active PRPL memory engine (`tree`, `slab`, or `heap`) —
//! eliminating all `prpl_val_t` boxing, `pv_clone`, and dynamic method dispatch.

pub(super) mod mutable;
use crate::escape_c_str;
use prpl_check::Ty;
use prpl_pir::visit::{Visitor, walk_expr};
use prpl_pir::{PirExpr, PirFn, PirModule, PirPrintPart, PirStmt};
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
                Ty::Text => Some(Self::TextList),
                _ => None,
            },
            _ => None,
        }
    }

    const fn list_accessor(self) -> Option<(Self, &'static str)> {
        match self {
            Self::FloatList => Some((Self::Float, "prpl_uvec_f64_at")),
            Self::IntList => Some((Self::Int, "prpl_uvec_i64_at")),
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

    fn accepts_assignment(self, op: AssignOp, value: Option<Self>) -> bool {
        value == Some(self)
            && match op {
                AssignOp::Set => true,
                AssignOp::Add | AssignOp::Sub | AssignOp::Mul => {
                    matches!(self, Self::Int | Self::Float)
                }
                AssignOp::Div => self == Self::Float,
            }
    }

    fn unbox_argument(self, arg_c: &str) -> String {
        match self {
            UTy::Int => format!("({arg_c}.tag == PV_INT ? {arg_c}.as.i : 0)"),
            UTy::Float => {
                format!("({arg_c}.tag == PV_FLOAT ? {arg_c}.as.f : (double){arg_c}.as.i)")
            }
            UTy::Bool => format!("pv_truthy({arg_c})"),
            UTy::Text => {
                format!("prpl_utext_from_cstr({arg_c}.tag == PV_TEXT ? {arg_c}.as.s : \"\")")
            }
            UTy::IntList => format!("prpl_uvec_i64_from_pv({arg_c})"),
            UTy::FloatList => format!("prpl_uvec_f64_from_pv({arg_c})"),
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
            Self::TextList => "prpl_uvec_text_t",
            Self::Void => "void",
        }
    }
}

/// Signature of a function eligible for unboxed native C11 specialization.
#[derive(Debug, Clone)]
pub(super) struct UnboxedSig {
    pub(super) params: Vec<(String, UTy)>,
    pub(super) ret: UTy,
    pub(super) allocates_locals: bool,
}

fn candidate_signature(f: &PirFn, overloaded_bases: &BTreeSet<String>) -> Option<UnboxedSig> {
    let base = f.name.split('$').next().unwrap_or(&f.name);
    if overloaded_bases.contains(base)
        || f.is_generator
        || f.is_decorator
        || super::requires_call_wrapper(f)
    {
        return None;
    }
    let ret = UTy::from_ty(&f.ret)?;
    if matches!(ret, UTy::IntList | UTy::FloatList | UTy::TextList) {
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
    Some(UnboxedSig {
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
            if check_block(&f.body, &mut env, &sigs, &mut allocs) {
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

fn check_block(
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

fn check_assign_target(
    target: &PirExpr,
    op: AssignOp,
    value: &PirExpr,
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    allocs: &mut bool,
) -> bool {
    if op != AssignOp::Set {
        return false;
    }
    let PirExpr::Index { base, index, .. } = target else {
        return false;
    };
    let PirExpr::Var(bname, _) = base.as_ref() else {
        return false;
    };
    let Some(&ty @ (UTy::IntList | UTy::FloatList)) = env.get(bname) else {
        return false;
    };
    indexed_item(ty, index, env, sigs, allocs)
        .is_some_and(|item| check_expr(value, env, sigs, allocs) == Some(item))
}

fn single_print_expression(parts: &[PirPrintPart]) -> Option<&PirExpr> {
    match parts {
        [PirPrintPart::Expr(value, _)] => Some(value),
        _ => None,
    }
}

fn check_stmt(
    stmt: &PirStmt,
    env: &mut BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    allocs: &mut bool,
) -> bool {
    match stmt {
        PirStmt::Let { name, value, .. } => check_expr(value, env, sigs, allocs)
            .filter(|ty| *ty != UTy::Void)
            .is_some_and(|ty| {
                env.insert(name.clone(), ty);
                true
            }),
        PirStmt::Assign { name, op, value } => env
            .get(name)
            .is_some_and(|ty| ty.accepts_assignment(*op, check_expr(value, env, sigs, allocs))),
        PirStmt::AssignTarget { target, op, value } => {
            check_assign_target(target, *op, value, env, sigs, allocs)
        }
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
        PirStmt::ForRange {
            var,
            start,
            end,
            body,
        } => {
            let mut loop_env = env.clone();
            loop_env.insert(var.clone(), UTy::Int);
            [start, end]
                .into_iter()
                .all(|e| check_expr(e, env, sigs, allocs) == Some(UTy::Int))
                && check_block(body, &mut loop_env, sigs, allocs)
        }
        PirStmt::While { cond, body } => {
            check_expr(cond, env, sigs, allocs) == Some(UTy::Bool)
                && check_block(body, env, sigs, allocs)
        }
        PirStmt::Forever { body } => check_block(body, env, sigs, allocs),
        PirStmt::Stop | PirStmt::Skip => true,
        PirStmt::Return(opt) => opt
            .as_ref()
            .is_none_or(|e| check_expr(e, env, sigs, allocs).is_some()),
        PirStmt::Print(parts) => {
            single_print_expression(parts).and_then(|value| check_expr(value, env, sigs, allocs))
                == Some(UTy::Int)
        }
        PirStmt::Expr(e) => check_expr(e, env, sigs, allocs).is_some(),
        _ => false,
    }
}

fn check_binary_ty(op: BinOp, lt: UTy, rt: UTy) -> Option<UTy> {
    if lt != rt {
        return None;
    }
    match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul if matches!(lt, UTy::Int | UTy::Float) => Some(lt),
        BinOp::Div if lt == UTy::Float => Some(UTy::Float),
        BinOp::Rem if lt == UTy::Int => Some(UTy::Int),
        BinOp::Eq | BinOp::Ne if matches!(lt, UTy::Int | UTy::Float | UTy::Bool | UTy::Text) => {
            Some(UTy::Bool)
        }
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge if matches!(lt, UTy::Int | UTy::Float) => {
            Some(UTy::Bool)
        }
        BinOp::And | BinOp::Or if lt == UTy::Bool => Some(UTy::Bool),
        _ => None,
    }
}

fn indexed_item(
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
        _ => None,
    }
}

fn check_expr(
    expr: &PirExpr,
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    allocs: &mut bool,
) -> Option<UTy> {
    match expr {
        PirExpr::Unary { op, expr: inner } => check_expr(inner, env, sigs, allocs)?.unary(*op),
        PirExpr::Binary {
            op, left, right, ..
        } => check_binary_ty(
            *op,
            check_expr(left, env, sigs, allocs)?,
            check_expr(right, env, sigs, allocs)?,
        ),
        PirExpr::Index { base, index, .. } => {
            let base_ty = check_expr(base, env, sigs, allocs)?;
            indexed_item(base_ty, index, env, sigs, allocs)
        }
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
        ("len", [UTy::IntList | UTy::FloatList | UTy::TextList | UTy::Text])
        | ("div", [UTy::Int, UTy::Int])
        | ("int", [UTy::Int | UTy::Float])
        | ("abs", [UTy::Int]) => Some(UTy::Int),
        ("float" | "sqrt", [UTy::Int | UTy::Float]) | ("abs", [UTy::Float]) => Some(UTy::Float),
        ("fill", [UTy::Int, UTy::Int]) => {
            *allocs = true;
            Some(UTy::IntList)
        }
        _ => {
            let signature = sigs.get(callee)?;
            signature
                .params
                .iter()
                .map(|(_, ty)| ty)
                .eq(types.iter())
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
            .map(|(n, t)| format!("{} prpl_uv_{n}", t.c_type()))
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
    for (pname, _) in &sig.params {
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
        tmp_id: 0,
        declarations: String::new(),
    };
    let mut body = String::new();
    ctx.emit_block(&mut body, &f.body, &mut env, 1);
    out.push_str(&ctx.declarations);
    out.push_str(&body);
    if sig.allocates_locals {
        let _ = writeln!(out, "    prpl_arena_rewind(_umark);");
    }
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
        UTy::Void | UTy::FloatList | UTy::IntList | UTy::TextList => {}
    }
    let _ = writeln!(out, "}}");
}

pub(super) fn emit_boxed_bridge(out: &mut String, name: &str, sig: &UnboxedSig) {
    let _ = writeln!(
        out,
        "static prpl_val_t prpl_fn_{name}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv) {{"
    );
    let _ = writeln!(out, "    (void)_env; (void)_argc; (void)_argv;");
    let needs_conv_mark = sig
        .params
        .iter()
        .any(|(_, t)| matches!(t, UTy::IntList | UTy::TextList))
        && sig.ret != UTy::Text;
    if needs_conv_mark {
        let _ = writeln!(out, "    prpl_arena_mark_t _cmark = prpl_arena_save();");
    }
    let mut call_args = Vec::with_capacity(sig.params.len());
    for (idx, (pname, pty)) in sig.params.iter().enumerate() {
        let arg_c = format!("({idx} < _argc ? _argv[{idx}] : pv_null())");
        let conv = pty.unbox_argument(&arg_c);
        let _ = writeln!(out, "    {} _ua_{pname} = {conv};", pty.c_type());
        call_args.push(format!("_ua_{pname}"));
    }
    let call_str = format!("prpl_ufn_{name}({})", call_args.join(", "));
    if sig.ret == UTy::Void {
        let _ = writeln!(out, "    {call_str};");
        if needs_conv_mark {
            let _ = writeln!(out, "    prpl_arena_rewind(_cmark);");
        }
        let _ = writeln!(out, "    return pv_null();\n}}");
        return;
    }
    let _ = writeln!(out, "    {} _ur = {call_str};", sig.ret.c_type());
    if needs_conv_mark {
        let _ = writeln!(out, "    prpl_arena_rewind(_cmark);");
    }
    let boxed = match sig.ret {
        UTy::Int => "pv_int(_ur)",
        UTy::Float => "pv_float(_ur)",
        UTy::Bool => "pv_bool(_ur)",
        UTy::Text => "pv_text(_ur.ptr)",
        UTy::Void | UTy::FloatList | UTy::IntList | UTy::TextList => "pv_null()",
    };
    let _ = writeln!(out, "    return {boxed};\n}}");
}

struct UEmitCtx<'a> {
    declarations: String,
    sigs: &'a BTreeMap<String, UnboxedSig>,
    ret: UTy,
    has_mark: bool,
    tmp_id: usize,
}

impl UEmitCtx<'_> {
    fn fresh(&mut self, p: &str) -> String {
        self.tmp_id += 1;
        format!("_{p}{}", self.tmp_id)
    }

    fn emit_block(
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
            if self.has_mark {
                let _ = writeln!(out, "{pad}prpl_arena_rewind(_umark);");
            }
            let _ = writeln!(out, "{pad}return;");
            return;
        };
        let (vc, _) = self.emit_expr(e, env);
        if self.has_mark {
            let rv = self.fresh("urv");
            let _ = writeln!(out, "{pad}{} {rv} = {vc};", self.ret.c_type());
            let _ = writeln!(out, "{pad}prpl_arena_rewind(_umark);");
            let _ = writeln!(out, "{pad}return {rv};");
        } else {
            let _ = writeln!(out, "{pad}return {vc};");
        }
    }

    fn emit_for_range(
        &mut self,
        out: &mut String,
        var: &str,
        (start, end): (&PirExpr, &PirExpr),
        body: &[PirStmt],
        env: &mut BTreeMap<String, UTy>,
        indent: usize,
    ) {
        let pad = "    ".repeat(indent);
        let (sc, _) = self.emit_expr(start, env);
        let (ec, _) = self.emit_expr(end, env);
        let ev = self.fresh("ue");
        let _ = writeln!(
            out,
            "{pad}int64_t {ev} = {ec};\n{pad}for (int64_t prpl_uv_{var} = {sc}; prpl_uv_{var} < {ev}; ++prpl_uv_{var}) {{"
        );
        let prev = env.insert(var.to_owned(), UTy::Int);
        self.emit_block(out, body, env, indent + 1);
        if let Some(p) = prev {
            env.insert(var.to_owned(), p);
        } else {
            env.remove(var);
        }
        let _ = writeln!(out, "{pad}}}");
    }

    fn emit_index_assignment(
        &mut self,
        out: &mut String,
        pad: &str,
        target: &PirExpr,
        value: &PirExpr,
        env: &BTreeMap<String, UTy>,
    ) {
        if let PirExpr::Index { base, index, .. } = target
            && let PirExpr::Var(bname, _) = base.as_ref()
        {
            let (ic, _) = self.emit_expr(index, env);
            let (vc, _) = self.emit_expr(value, env);
            let _ = writeln!(
                out,
                "{pad}prpl_uv_{bname}.data[pv_resolve_idx({ic}, prpl_uv_{bname}.len, 0)] = {vc};"
            );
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
            PirStmt::Let { name, value, .. } => {
                let (vc, vt) = self.emit_expr(value, env);
                let _ = writeln!(
                    out,
                    "{pad}{} prpl_uv_{name} = {vc};\n{pad}(void)prpl_uv_{name};",
                    vt.c_type()
                );
                env.insert(name.clone(), vt);
            }
            PirStmt::Assign { name, op, value } => {
                let (vc, _) = self.emit_expr(value, env);
                crate::emit_sync::emit_scalar_assignment(
                    out,
                    &pad,
                    &format!("prpl_uv_{name}"),
                    *op,
                    &vc,
                    env.get(name) == Some(&UTy::Int),
                );
            }
            PirStmt::AssignTarget { target, value, .. } => {
                self.emit_index_assignment(out, &pad, target, value, env);
            }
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
            PirStmt::ForRange {
                var,
                start,
                end,
                body,
            } => self.emit_for_range(out, var, (start, end), body, env, indent),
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
            PirStmt::Stop => {
                let _ = writeln!(out, "{pad}break;");
            }
            PirStmt::Skip => {
                let _ = writeln!(out, "{pad}continue;");
            }
            PirStmt::Return(opt) => self.emit_return(out, &pad, opt.as_ref(), env),
            PirStmt::Print(parts) => {
                if let [PirPrintPart::Expr(value, _)] = parts.as_slice() {
                    let (value, _) = self.emit_expr(value, env);
                    let _ = writeln!(out, "{pad}prpl_print_i64({value});");
                }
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
        env: &BTreeMap<String, UTy>,
    ) -> (String, UTy) {
        let (lc, lt) = self.emit_expr(left, env);
        let (rc, _) = self.emit_expr(right, env);
        if lt == UTy::Text && matches!(op, BinOp::Eq | BinOp::Ne) {
            // Sequence calls inside the expression so loop conditions and
            // short-circuit branches evaluate them only when needed.
            let a = self.fresh("left");
            let b = self.fresh("right");
            let _ = writeln!(self.declarations, "    prpl_utext_t {a}, {b};");
            let eq = format!(
                "({a} = {lc}, {b} = {rc}, {a}.len == {b}.len && memcmp({a}.ptr, {b}.ptr, (size_t){a}.len) == 0)"
            );
            return (
                if op == BinOp::Eq {
                    eq
                } else {
                    format!("(!{eq})")
                },
                UTy::Bool,
            );
        }
        if lt == UTy::Int
            && let Some(checked) = crate::emit_sync::checked_binary_i64(op, &lc, &rc)
        {
            return (checked, UTy::Int);
        }
        let out_t = check_binary_ty(op, lt, lt).expect(prpl_diag::driver::UNBOXED_OPERATION_TYPE);
        let ops = crate::emit_sync::c_infix_symbol(op)
            .expect(prpl_diag::driver::UNBOXED_OPERATION_SYMBOL);
        (format!("(({lc}) {ops} ({rc}))"), out_t)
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
            "fill" => (
                format!("prpl_uvec_i64_fill({}, {})", cargs[0].0, cargs[1].0),
                UTy::IntList,
            ),
            other => {
                let ret = self.sigs.get(other).map_or(UTy::Int, |s| s.ret);
                let joined = cargs
                    .into_iter()
                    .map(|(c, _)| c)
                    .collect::<Vec<_>>()
                    .join(", ");
                (format!("prpl_ufn_{other}({joined})"), ret)
            }
        }
    }

    fn emit_method_expr(
        &mut self,
        receiver: &PirExpr,
        method: &str,
        args: &[PirExpr],
        env: &BTreeMap<String, UTy>,
    ) -> (String, UTy) {
        let PirExpr::Var(mod_name, _) = receiver else {
            return ("INT64_C(0)".to_owned(), UTy::Int);
        };
        let cargs: Vec<String> = args.iter().map(|a| self.emit_expr(a, env).0).collect();
        let c = match (mod_name.as_str(), method) {
            ("text", "byte_len") => format!("({}).len", cargs[0]),
            ("text", "byte_at") => {
                format!("prpl_utext_byte_at({}, {})", cargs[0], cargs[1])
            }
            ("bits", "and") => format!(
                "((int64_t)((uint64_t)({}) & (uint64_t)({})))",
                cargs[0], cargs[1]
            ),
            ("bits", "or") => format!(
                "((int64_t)((uint64_t)({}) | (uint64_t)({})))",
                cargs[0], cargs[1]
            ),
            ("bits", "xor") => format!(
                "((int64_t)((uint64_t)({}) ^ (uint64_t)({})))",
                cargs[0], cargs[1]
            ),
            ("bits", "not") => format!("((int64_t)(~(uint64_t)({})))", cargs[0]),
            ("bits", "shl") => format!(
                "((int64_t)((uint64_t)({}) << ((uint64_t)({}) & 63u)))",
                cargs[0], cargs[1]
            ),
            ("bits", "shr") => format!(
                "((int64_t)((uint64_t)({}) >> ((uint64_t)({}) & 63u)))",
                cargs[0], cargs[1]
            ),
            ("bits", "wrap_add") => format!(
                "((int64_t)((uint64_t)({}) + (uint64_t)({})))",
                cargs[0], cargs[1]
            ),
            ("bits", "wrap_sub") => format!(
                "((int64_t)((uint64_t)({}) - (uint64_t)({})))",
                cargs[0], cargs[1]
            ),
            ("bits", "wrap_mul") => format!(
                "((int64_t)((uint64_t)({}) * (uint64_t)({})))",
                cargs[0], cargs[1]
            ),
            _ => "INT64_C(0)".to_owned(),
        };
        (c, UTy::Int)
    }

    fn emit_expr(&mut self, expr: &PirExpr, env: &BTreeMap<String, UTy>) -> (String, UTy) {
        match expr {
            PirExpr::Int(n) => (crate::emit_val_ext::integer_literal(*n), UTy::Int),
            PirExpr::Float(f) => (format!("{f:?}"), UTy::Float),
            PirExpr::Bool(b) => (b.to_string(), UTy::Bool),
            PirExpr::ListLen(name) => (format!("prpl_uv_{name}.len"), UTy::Int),
            PirExpr::Text(s) => (
                format!("prpl_utext_from_cstr(\"{}\")", escape_c_str(s)),
                UTy::Text,
            ),
            PirExpr::Var(name, _) => (
                format!("prpl_uv_{name}"),
                env.get(name).copied().unwrap_or(UTy::Int),
            ),
            PirExpr::Unary { op, expr: inner } => {
                let (ic, it) = self.emit_expr(inner, env);
                (
                    match op {
                        UnaryOp::Neg if it == UTy::Int => format!("prpl_neg_i64({ic}, 0)"),
                        UnaryOp::Neg => format!("(-({ic}))"),
                        UnaryOp::Not => format!("(!({ic}))"),
                    },
                    it,
                )
            }
            PirExpr::Binary {
                op, left, right, ..
            } => self.emit_binary_expr(*op, left, right, env),
            PirExpr::Index { base, index, .. } => {
                let (bc, bt) = self.emit_expr(base, env);
                let (ic, _) = self.emit_expr(index, env);
                let (et, get) = bt
                    .list_accessor()
                    .expect("unboxed index has a checked list type");
                (format!("{get}({bc}, {ic})"), et)
            }
            PirExpr::Call {
                callee, args, line, ..
            } => self.emit_call_expr(callee, args, env, *line),
            PirExpr::MethodCall {
                receiver,
                method,
                args,
                ..
            } => self.emit_method_expr(receiver, method, args, env),
            _ => ("INT64_C(0)".to_owned(), UTy::Int),
        }
    }
}

#[cfg(test)]
mod unboxed_tests;
