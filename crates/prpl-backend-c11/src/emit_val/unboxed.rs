//! General-purpose unboxed native C11 specialization for statically typed PRPL functions.
//!
//! When `prpl-check` has proven that a function's parameters, return type, and body
//! operate purely on unboxed primitives (`int`, `float`, `bool`, `text`, `list<int>`,
//! `list<text>`) plus native ops (`bits.*`, `text.byte_at`, `text.byte_len`, `fill`,
//! `len`, `div`), this emitter generates a direct `static ... prpl_ufn_<name>(...)`
//! using raw C11 `int64_t`, `double`, `bool`, `prpl_utext_t`, and `prpl_uvec_i64_t`
//! buffers backed by the active PRPL memory engine (`tree`, `slab`, or `heap`) —
//! eliminating all `prpl_val_t` boxing, `pv_clone`, and dynamic method dispatch.

use crate::escape_c_str;
use prpl_check::Ty;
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
                Ty::Text => Some(Self::TextList),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) const fn c_type(self) -> &'static str {
        match self {
            Self::Int => "int64_t",
            Self::Float => "double",
            Self::Bool => "bool",
            Self::Text => "prpl_utext_t",
            Self::IntList => "prpl_uvec_i64_t",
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

/// Analyze all functions in `module` and return those eligible for unboxed C11 emission.
pub(super) fn analyze_unboxed_fns(
    module: &PirModule,
    overloaded_bases: &BTreeSet<String>,
) -> BTreeMap<String, UnboxedSig> {
    let mut sigs = BTreeMap::new();
    for f in &module.functions {
        let base = f.name.split('$').next().unwrap_or(&f.name);
        if overloaded_bases.contains(base)
            || f.is_generator
            || f.is_isolated
            || f.has_rest_param
            || f.is_decorator
            || f.is_checkpoint
            || f.stage_name.is_some()
            || f.span_name.is_some()
            || !f.decorators.is_empty()
            || f.mut_params.iter().any(|m| *m)
            || f.param_defaults.iter().any(Option::is_some)
        {
            continue;
        }
        let Some(ret) = UTy::from_ty(&f.ret) else {
            continue;
        };
        if matches!(ret, UTy::IntList | UTy::TextList) {
            continue;
        }
        let mut params = Vec::with_capacity(f.params.len());
        let mut ok = true;
        for (pname, pty) in &f.params {
            match UTy::from_ty(pty) {
                Some(ut) if ut != UTy::Void => params.push((pname.clone(), ut)),
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            sigs.insert(
                f.name.clone(),
                UnboxedSig {
                    params,
                    ret,
                    allocates_locals: false,
                },
            );
        }
    }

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
    env.get(bname) == Some(&UTy::IntList)
        && check_expr(index, env, sigs, allocs) == Some(UTy::Int)
        && check_expr(value, env, sigs, allocs) == Some(UTy::Int)
}

fn check_stmt(
    stmt: &PirStmt,
    env: &mut BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    allocs: &mut bool,
) -> bool {
    match stmt {
        PirStmt::Let { name, value, .. } => {
            let Some(vt) = check_expr(value, env, sigs, allocs) else {
                return false;
            };
            if vt == UTy::Void {
                return false;
            }
            env.insert(name.clone(), vt);
            true
        }
        PirStmt::Assign { name, op, value } => {
            let (Some(&cur), Some(vt)) = (env.get(name), check_expr(value, env, sigs, allocs))
            else {
                return false;
            };
            match op {
                AssignOp::Set => cur == vt,
                AssignOp::Add | AssignOp::Sub | AssignOp::Mul => {
                    cur == vt && matches!(cur, UTy::Int | UTy::Float)
                }
                AssignOp::Div => cur == UTy::Float && vt == UTy::Float,
            }
        }
        PirStmt::AssignTarget { target, op, value } => {
            check_assign_target(target, *op, value, env, sigs, allocs)
        }
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            check_expr(cond, env, sigs, allocs) == Some(UTy::Bool)
                && check_block(then_body, env, sigs, allocs)
                && check_block(else_body, env, sigs, allocs)
        }
        PirStmt::ForRange {
            var,
            start,
            end,
            body,
        } => {
            if check_expr(start, env, sigs, allocs) != Some(UTy::Int)
                || check_expr(end, env, sigs, allocs) != Some(UTy::Int)
            {
                return false;
            }
            let prev = env.insert(var.clone(), UTy::Int);
            let ok = check_block(body, env, sigs, allocs);
            if let Some(p) = prev {
                env.insert(var.clone(), p);
            } else {
                env.remove(var);
            }
            ok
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

fn check_expr(
    expr: &PirExpr,
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    allocs: &mut bool,
) -> Option<UTy> {
    match expr {
        PirExpr::Int(_) => Some(UTy::Int),
        PirExpr::Float(_) => Some(UTy::Float),
        PirExpr::Bool(_) => Some(UTy::Bool),
        PirExpr::Text(_) => Some(UTy::Text),
        PirExpr::Var(name, _) => env.get(name).copied(),
        PirExpr::Unary { op, expr: inner } => {
            let t = check_expr(inner, env, sigs, allocs)?;
            match (op, t) {
                (UnaryOp::Neg, UTy::Int | UTy::Float) | (UnaryOp::Not, UTy::Bool) => Some(t),
                _ => None,
            }
        }
        PirExpr::Binary {
            op, left, right, ..
        } => check_binary_ty(
            *op,
            check_expr(left, env, sigs, allocs)?,
            check_expr(right, env, sigs, allocs)?,
        ),
        PirExpr::Index { base, index, .. } => {
            let bt = check_expr(base, env, sigs, allocs)?;
            if check_expr(index, env, sigs, allocs) != Some(UTy::Int) {
                return None;
            }
            match bt {
                UTy::IntList => Some(UTy::Int),
                UTy::TextList => Some(UTy::Text),
                _ => None,
            }
        }
        PirExpr::Call { callee, args, .. } => check_call(callee, args, env, sigs, allocs),
        PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => check_method_call(receiver, method, args, env, sigs, allocs),
        _ => None,
    }
}

fn check_call(
    callee: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    allocs: &mut bool,
) -> Option<UTy> {
    let mut arg_tys = Vec::with_capacity(args.len());
    for a in args {
        arg_tys.push(check_expr(a, env, sigs, allocs)?);
    }
    match callee {
        "len" if arg_tys.len() == 1 => match arg_tys[0] {
            UTy::IntList | UTy::TextList | UTy::Text => Some(UTy::Int),
            _ => None,
        },
        "div" if arg_tys == [UTy::Int, UTy::Int] => Some(UTy::Int),
        "int" if arg_tys.len() == 1 && matches!(arg_tys[0], UTy::Int | UTy::Float) => {
            Some(UTy::Int)
        }
        "float" if arg_tys.len() == 1 && matches!(arg_tys[0], UTy::Int | UTy::Float) => {
            Some(UTy::Float)
        }
        "fill" if arg_tys == [UTy::Int, UTy::Int] => {
            *allocs = true;
            Some(UTy::IntList)
        }
        other => {
            let sig = sigs.get(other)?;
            if sig.params.len() != arg_tys.len() {
                return None;
            }
            for ((_, pt), at) in sig.params.iter().zip(arg_tys.iter()) {
                if pt != at {
                    return None;
                }
            }
            Some(sig.ret)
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

/// Emit C forward declaration for `prpl_ufn_<name>`.
pub(super) fn emit_unboxed_proto(out: &mut String, name: &str, sig: &UnboxedSig) {
    let params = if sig.params.is_empty() {
        "void".to_owned()
    } else {
        sig.params
            .iter()
            .map(|(n, t)| format!("{} prpl_uv_{n}", t.c_type()))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let _ = writeln!(
        out,
        "static {} prpl_ufn_{name}({params});",
        sig.ret.c_type()
    );
}

/// Emit both the unboxed native implementation `prpl_ufn_<name>` and the thin
/// boxed wrapper `prpl_fn_<name>` so dynamic/top-level callers dispatch seamlessly.
pub(super) fn emit_unboxed_fn_and_bridge(
    out: &mut String,
    f: &PirFn,
    sig: &UnboxedSig,
    all_sigs: &BTreeMap<String, UnboxedSig>,
) {
    let params = if sig.params.is_empty() {
        "void".to_owned()
    } else {
        sig.params
            .iter()
            .map(|(n, t)| format!("{} prpl_uv_{n}", t.c_type()))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let _ = writeln!(
        out,
        "static {} prpl_ufn_{}({params}) {{",
        sig.ret.c_type(),
        f.name
    );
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
    };
    ctx.emit_block(out, &f.body, &mut env, 1);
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
        UTy::Void | UTy::IntList | UTy::TextList => {}
    }
    let _ = writeln!(out, "}}");
    emit_boxed_bridge(out, &f.name, sig);
}

fn emit_boxed_bridge(out: &mut String, name: &str, sig: &UnboxedSig) {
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
        let conv = match pty {
            UTy::Int => format!("({arg_c}.tag == PV_INT ? {arg_c}.as.i : 0)"),
            UTy::Float => {
                format!("({arg_c}.tag == PV_FLOAT ? {arg_c}.as.f : (double){arg_c}.as.i)")
            }
            UTy::Bool => format!("pv_truthy({arg_c})"),
            UTy::Text => {
                format!("prpl_utext_from_cstr({arg_c}.tag == PV_TEXT ? {arg_c}.as.s : \"\")")
            }
            UTy::IntList => format!("prpl_uvec_i64_from_pv({arg_c})"),
            UTy::TextList => format!("prpl_uvec_text_from_pv({arg_c})"),
            UTy::Void => "0".to_owned(),
        };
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
        UTy::Void | UTy::IntList | UTy::TextList => "pv_null()",
    };
    let _ = writeln!(out, "    return {boxed};\n}}");
}

struct UEmitCtx<'a> {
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
                let ops = match op {
                    AssignOp::Set => "=",
                    AssignOp::Add => "+=",
                    AssignOp::Sub => "-=",
                    AssignOp::Mul => "*=",
                    AssignOp::Div => "/=",
                };
                let _ = writeln!(out, "{pad}prpl_uv_{name} {ops} {vc};");
            }
            PirStmt::AssignTarget { target, value, .. } => {
                if let PirExpr::Index { base, index, .. } = target
                    && let PirExpr::Var(bname, _) = base.as_ref()
                {
                    let (ic, _) = self.emit_expr(index, env);
                    let (vc, _) = self.emit_expr(value, env);
                    let _ = writeln!(out, "{pad}prpl_uv_{bname}.data[{ic}] = {vc};");
                }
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
            let eq = format!(
                "(({lc}).len == ({rc}).len && memcmp(({lc}).ptr, ({rc}).ptr, (size_t)({lc}).len) == 0)"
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
        let (ops, out_t) = match op {
            BinOp::Sub => ("-", lt),
            BinOp::Mul => ("*", lt),
            BinOp::Div => ("/", UTy::Float),
            BinOp::Rem => ("%", UTy::Int),
            BinOp::Eq => ("==", UTy::Bool),
            BinOp::Ne => ("!=", UTy::Bool),
            BinOp::Lt => ("<", UTy::Bool),
            BinOp::Le => ("<=", UTy::Bool),
            BinOp::Gt => (">", UTy::Bool),
            BinOp::Ge => (">=", UTy::Bool),
            BinOp::And => ("&&", UTy::Bool),
            BinOp::Or => ("||", UTy::Bool),
            BinOp::Add | BinOp::Pow => ("+", lt),
        };
        (format!("(({lc}) {ops} ({rc}))"), out_t)
    }

    fn emit_call_expr(
        &mut self,
        callee: &str,
        args: &[PirExpr],
        env: &BTreeMap<String, UTy>,
    ) -> (String, UTy) {
        let cargs: Vec<(String, UTy)> = args.iter().map(|a| self.emit_expr(a, env)).collect();
        match callee {
            "len" => (format!("({}).len", cargs[0].0), UTy::Int),
            "div" => (format!("(({}) / ({}))", cargs[0].0, cargs[1].0), UTy::Int),
            "int" => (format!("((int64_t)({}))", cargs[0].0), UTy::Int),
            "float" => (format!("((double)({}))", cargs[0].0), UTy::Float),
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
                format!("((int64_t)(uint8_t)(({}).ptr[{}]))", cargs[0], cargs[1])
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
            PirExpr::Int(n) => (format!("INT64_C({n})"), UTy::Int),
            PirExpr::Float(f) => (format!("{f:?}"), UTy::Float),
            PirExpr::Bool(b) => (if *b { "true" } else { "false" }.to_owned(), UTy::Bool),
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
                let et = if bt == UTy::TextList {
                    UTy::Text
                } else {
                    UTy::Int
                };
                (format!("({bc}).data[{ic}]"), et)
            }
            PirExpr::Call { callee, args, .. } => self.emit_call_expr(callee, args, env),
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
mod unboxed_tests {
    use super::*;

    fn mk_fn(name: &str, params: Vec<(&str, Ty)>, ret: Ty, body: Vec<PirStmt>) -> PirFn {
        let n = params.len();
        PirFn {
            name: name.to_owned(),
            params: params.into_iter().map(|(s, t)| (s.to_owned(), t)).collect(),
            ret,
            body,
            wait_kind: prpl_check::WaitKind::Sync,
            is_generator: false,
            is_isolated: false,
            is_gpu: false,
            is_decorator: false,
            is_checkpoint: false,
            has_rest_param: false,
            stage_name: None,
            span_name: None,
            decorators: Vec::new(),
            mut_params: vec![false; n],
            param_defaults: vec![None; n],
        }
    }

    fn mk_mod(functions: Vec<PirFn>) -> PirModule {
        PirModule {
            records: BTreeMap::new(),
            record_field_c_types: BTreeMap::new(),
            record_field_arrays: BTreeMap::new(),
            type_checks: BTreeMap::new(),
            enums: BTreeMap::new(),
            packed_records: BTreeSet::new(),
            record_aligns: BTreeMap::new(),
            imports: Vec::new(),
            externs: Vec::new(),
            functions,
            main_stmts: Vec::new(),
            tests: Vec::new(),
            proves: Vec::new(),
            build_meta: prpl_pir::PirBuildMeta::default(),
        }
    }

    fn var(s: &str) -> PirExpr {
        PirExpr::Var(s.to_owned(), Ty::Int)
    }

    #[test]
    fn test_uty_from_ty_all_variants() {
        assert_eq!(UTy::from_ty(&Ty::Int), Some(UTy::Int));
        assert_eq!(UTy::from_ty(&Ty::Float), Some(UTy::Float));
        assert_eq!(UTy::from_ty(&Ty::Bool), Some(UTy::Bool));
        assert_eq!(UTy::from_ty(&Ty::Text), Some(UTy::Text));
        assert_eq!(UTy::from_ty(&Ty::Void), Some(UTy::Void));
        assert_eq!(
            UTy::from_ty(&Ty::List(Box::new(Ty::Int))),
            Some(UTy::IntList)
        );
        assert_eq!(
            UTy::from_ty(&Ty::List(Box::new(Ty::Text))),
            Some(UTy::TextList)
        );
        assert_eq!(UTy::from_ty(&Ty::List(Box::new(Ty::Bool))), None);
        assert_eq!(UTy::from_ty(&Ty::Unknown), None);
    }

    #[test]
    fn test_analyze_unboxed_eligibility_filters() {
        let ok_fn = mk_fn(
            "ok",
            vec![("x", Ty::Int)],
            Ty::Int,
            vec![PirStmt::Return(Some(var("x")))],
        );
        let mut gen_fn = ok_fn.clone();
        gen_fn.name = "gen".into();
        gen_fn.is_generator = true;
        let mut iso_fn = ok_fn.clone();
        iso_fn.name = "iso".into();
        iso_fn.is_isolated = true;
        let mut rest_fn = ok_fn.clone();
        rest_fn.name = "rest".into();
        rest_fn.has_rest_param = true;
        let mut dec_fn = ok_fn.clone();
        dec_fn.name = "dec".into();
        dec_fn.is_decorator = true;
        let mut chk_fn = ok_fn.clone();
        chk_fn.name = "chk".into();
        chk_fn.is_checkpoint = true;
        let void_param = mk_fn("vp", vec![("v", Ty::Void)], Ty::Int, vec![]);
        let ovl = mk_fn("ovl$1", vec![("x", Ty::Int)], Ty::Int, vec![]);

        let m = mk_mod(vec![
            ok_fn, gen_fn, iso_fn, rest_fn, dec_fn, chk_fn, void_param, ovl,
        ]);
        let mut overloaded = BTreeSet::new();
        overloaded.insert("ovl".to_owned());
        let sigs = analyze_unboxed_fns(&m, &overloaded);
        assert!(sigs.contains_key("ok"));
        for rejected in ["gen", "iso", "rest", "dec", "chk", "vp", "ovl$1"] {
            assert!(!sigs.contains_key(rejected), "{rejected} must be rejected");
        }
    }

    #[test]
    fn test_check_assign_target_matrix() {
        let mut env = BTreeMap::new();
        env.insert("xs".to_owned(), UTy::IntList);
        env.insert("ts".to_owned(), UTy::TextList);
        env.insert("i".to_owned(), UTy::Int);
        env.insert("f".to_owned(), UTy::Float);
        let sigs = BTreeMap::new();
        let mut allocs = false;
        let idx_ok = PirExpr::Index {
            base: Box::new(var("xs")),
            index: Box::new(var("i")),
            ty: Ty::Int,
        };
        assert!(check_assign_target(
            &idx_ok,
            AssignOp::Set,
            &PirExpr::Int(5),
            &env,
            &sigs,
            &mut allocs
        ));
        assert!(!check_assign_target(
            &idx_ok,
            AssignOp::Add,
            &PirExpr::Int(5),
            &env,
            &sigs,
            &mut allocs
        ));
        let bad_base = PirExpr::Index {
            base: Box::new(var("ts")),
            index: Box::new(var("i")),
            ty: Ty::Text,
        };
        assert!(!check_assign_target(
            &bad_base,
            AssignOp::Set,
            &PirExpr::Int(5),
            &env,
            &sigs,
            &mut allocs
        ));
        let bad_idx = PirExpr::Index {
            base: Box::new(var("xs")),
            index: Box::new(var("f")),
            ty: Ty::Int,
        };
        assert!(!check_assign_target(
            &bad_idx,
            AssignOp::Set,
            &PirExpr::Int(5),
            &env,
            &sigs,
            &mut allocs
        ));
        assert!(!check_assign_target(
            &idx_ok,
            AssignOp::Set,
            &var("f"),
            &env,
            &sigs,
            &mut allocs
        ));
    }

    #[test]
    fn test_check_stmt_let_and_assign() {
        let mut sigs = BTreeMap::new();
        sigs.insert(
            "vfn".to_owned(),
            UnboxedSig {
                params: vec![],
                ret: UTy::Void,
                allocates_locals: false,
            },
        );
        let mut env = BTreeMap::from([
            ("a".to_owned(), UTy::Int),
            ("f".to_owned(), UTy::Float),
            ("b".to_owned(), UTy::Bool),
            ("xs".to_owned(), UTy::IntList),
        ]);
        let mut allocs = false;
        let ok_let = PirStmt::Let {
            name: "k".into(),
            ty: Ty::Int,
            value: PirExpr::Int(1),
        };
        let bad_let = PirStmt::Let {
            name: "bad".into(),
            ty: Ty::Void,
            value: PirExpr::Call {
                callee: "vfn".into(),
                args: vec![],
                ret_ty: Ty::Void,
            },
        };
        assert!(check_stmt(&ok_let, &mut env, &sigs, &mut allocs));
        assert!(!check_stmt(&bad_let, &mut env, &sigs, &mut allocs));

        let assign_cases = [
            ("a", AssignOp::Set, PirExpr::Int(2), true),
            ("a", AssignOp::Set, PirExpr::Float(1.0), false),
            ("a", AssignOp::Add, PirExpr::Int(1), true),
            ("b", AssignOp::Add, PirExpr::Bool(true), false),
            ("a", AssignOp::Add, PirExpr::Float(1.0), false),
            ("f", AssignOp::Div, PirExpr::Float(2.0), true),
            ("a", AssignOp::Div, PirExpr::Int(2), false),
            ("f", AssignOp::Div, PirExpr::Int(2), false),
        ];
        for (name, op, value, expect) in assign_cases {
            let st = PirStmt::Assign {
                name: name.into(),
                op,
                value,
            };
            assert_eq!(check_stmt(&st, &mut env, &sigs, &mut allocs), expect);
        }
        let target_ok = PirStmt::AssignTarget {
            target: PirExpr::Index {
                base: Box::new(var("xs")),
                index: Box::new(PirExpr::Int(0)),
                ty: Ty::Int,
            },
            op: AssignOp::Set,
            value: PirExpr::Int(9),
        };
        assert!(check_stmt(&target_ok, &mut env, &sigs, &mut allocs));
    }

    #[test]
    fn test_check_stmt_control_flow() {
        let sigs = BTreeMap::new();
        let mut env = BTreeMap::new();
        let mut allocs = false;
        let cases = [
            (
                PirStmt::If {
                    cond: PirExpr::Bool(true),
                    then_body: vec![PirStmt::Stop],
                    else_body: vec![PirStmt::Skip],
                },
                true,
            ),
            (
                PirStmt::If {
                    cond: PirExpr::Int(1),
                    then_body: vec![],
                    else_body: vec![],
                },
                false,
            ),
            (
                PirStmt::ForRange {
                    var: "j".into(),
                    start: PirExpr::Int(0),
                    end: PirExpr::Int(3),
                    body: vec![PirStmt::Skip],
                },
                true,
            ),
            (
                PirStmt::ForRange {
                    var: "j".into(),
                    start: PirExpr::Float(0.0),
                    end: PirExpr::Int(3),
                    body: vec![],
                },
                false,
            ),
            (
                PirStmt::ForRange {
                    var: "j".into(),
                    start: PirExpr::Int(0),
                    end: PirExpr::Float(3.0),
                    body: vec![],
                },
                false,
            ),
            (
                PirStmt::While {
                    cond: PirExpr::Bool(false),
                    body: vec![PirStmt::Stop],
                },
                true,
            ),
            (
                PirStmt::While {
                    cond: PirExpr::Int(1),
                    body: vec![],
                },
                false,
            ),
            (
                PirStmt::While {
                    cond: PirExpr::Bool(true),
                    body: vec![PirStmt::Expr(PirExpr::Null)],
                },
                false,
            ),
            (
                PirStmt::Forever {
                    body: vec![PirStmt::Stop],
                },
                true,
            ),
            (PirStmt::Return(Some(PirExpr::Int(0))), true),
            (PirStmt::Expr(PirExpr::Int(0)), true),
        ];
        for (st, expect) in cases {
            assert_eq!(check_stmt(&st, &mut env, &sigs, &mut allocs), expect);
        }
    }

    #[test]
    fn test_check_binary_matrix() {
        let cases = [
            (BinOp::Add, UTy::Int, UTy::Float, None),
            (BinOp::Add, UTy::Int, UTy::Int, Some(UTy::Int)),
            (BinOp::Add, UTy::Bool, UTy::Bool, None),
            (BinOp::Div, UTy::Float, UTy::Float, Some(UTy::Float)),
            (BinOp::Div, UTy::Int, UTy::Int, None),
            (BinOp::Rem, UTy::Int, UTy::Int, Some(UTy::Int)),
            (BinOp::Rem, UTy::Float, UTy::Float, None),
            (BinOp::Eq, UTy::Text, UTy::Text, Some(UTy::Bool)),
            (BinOp::Eq, UTy::IntList, UTy::IntList, None),
            (BinOp::Lt, UTy::Float, UTy::Float, Some(UTy::Bool)),
            (BinOp::Lt, UTy::Bool, UTy::Bool, None),
            (BinOp::And, UTy::Bool, UTy::Bool, Some(UTy::Bool)),
            (BinOp::And, UTy::Int, UTy::Int, None),
        ];
        for (op, lt, rt, expect) in cases {
            assert_eq!(check_binary_ty(op, lt, rt), expect);
        }
    }

    #[test]
    fn test_check_expr_matrix() {
        let env = BTreeMap::from([
            ("xs".to_owned(), UTy::IntList),
            ("ts".to_owned(), UTy::TextList),
            ("s".to_owned(), UTy::Text),
        ]);
        let sigs = BTreeMap::new();
        let mut allocs = false;
        let cases = [
            (PirExpr::Int(1), Some(UTy::Int)),
            (PirExpr::Float(1.0), Some(UTy::Float)),
            (PirExpr::Bool(true), Some(UTy::Bool)),
            (PirExpr::Text("a".into()), Some(UTy::Text)),
            (var("xs"), Some(UTy::IntList)),
            (
                PirExpr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(PirExpr::Int(1)),
                },
                Some(UTy::Int),
            ),
            (
                PirExpr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(PirExpr::Bool(true)),
                },
                Some(UTy::Bool),
            ),
            (
                PirExpr::Index {
                    base: Box::new(var("xs")),
                    index: Box::new(PirExpr::Int(0)),
                    ty: Ty::Int,
                },
                Some(UTy::Int),
            ),
            (
                PirExpr::Index {
                    base: Box::new(var("ts")),
                    index: Box::new(PirExpr::Int(0)),
                    ty: Ty::Text,
                },
                Some(UTy::Text),
            ),
            (
                PirExpr::Index {
                    base: Box::new(var("xs")),
                    index: Box::new(PirExpr::Float(0.0)),
                    ty: Ty::Int,
                },
                None,
            ),
            (
                PirExpr::Call {
                    callee: "len".into(),
                    args: vec![var("xs")],
                    ret_ty: Ty::Int,
                },
                Some(UTy::Int),
            ),
            (
                PirExpr::MethodCall {
                    receiver: Box::new(var("text")),
                    method: "byte_len".into(),
                    args: vec![var("s")],
                    ret_ty: Ty::Int,
                },
                Some(UTy::Int),
            ),
        ];
        for (e, expect) in cases {
            assert_eq!(check_expr(&e, &env, &sigs, &mut allocs), expect);
        }
    }

    #[test]
    fn test_check_call_matrix() {
        let env = BTreeMap::from([("xs".to_owned(), UTy::IntList), ("s".to_owned(), UTy::Text)]);
        let sigs = BTreeMap::from([(
            "add1".to_owned(),
            UnboxedSig {
                params: vec![("x".into(), UTy::Int)],
                ret: UTy::Int,
                allocates_locals: false,
            },
        )]);
        let mut allocs = false;
        let cases: [(&str, Vec<PirExpr>, Option<UTy>); 15] = [
            ("len", vec![var("xs")], Some(UTy::Int)),
            ("len", vec![PirExpr::Int(1)], None),
            ("len", vec![], None),
            (
                "div",
                vec![PirExpr::Int(4), PirExpr::Int(2)],
                Some(UTy::Int),
            ),
            ("div", vec![PirExpr::Int(4)], None),
            ("int", vec![PirExpr::Float(1.5)], Some(UTy::Int)),
            ("int", vec![PirExpr::Bool(true)], None),
            ("int", vec![], None),
            ("float", vec![PirExpr::Int(1)], Some(UTy::Float)),
            ("float", vec![PirExpr::Bool(true)], None),
            ("float", vec![], None),
            (
                "fill",
                vec![PirExpr::Int(3), PirExpr::Int(0)],
                Some(UTy::IntList),
            ),
            ("fill", vec![PirExpr::Int(3)], None),
            ("add1", vec![PirExpr::Int(1)], Some(UTy::Int)),
            ("add1", vec![PirExpr::Float(1.0)], None),
        ];
        for (callee, args, expect) in cases {
            assert_eq!(check_call(callee, &args, &env, &sigs, &mut allocs), expect);
        }
        assert_eq!(check_call("add1", &[], &env, &sigs, &mut allocs), None);
        assert!(allocs);
    }

    #[test]
    fn test_check_method_call_matrix() {
        let env = BTreeMap::from([("s".to_owned(), UTy::Text)]);
        let sigs = BTreeMap::new();
        let mut allocs = false;
        let cases: [(&str, &str, Vec<PirExpr>, Option<UTy>); 8] = [
            ("text", "byte_len", vec![var("s")], Some(UTy::Int)),
            ("text", "byte_len", vec![PirExpr::Int(0)], None),
            (
                "text",
                "byte_at",
                vec![var("s"), PirExpr::Int(0)],
                Some(UTy::Int),
            ),
            ("text", "byte_at", vec![var("s")], None),
            (
                "bits",
                "and",
                vec![PirExpr::Int(1), PirExpr::Int(2)],
                Some(UTy::Int),
            ),
            ("bits", "and", vec![PirExpr::Int(1)], None),
            ("bits", "not", vec![PirExpr::Int(1)], Some(UTy::Int)),
            ("bits", "not", vec![PirExpr::Bool(true)], None),
        ];
        for (m, f, args, expect) in cases {
            assert_eq!(
                check_method_call(&var(m), f, &args, &env, &sigs, &mut allocs),
                expect
            );
        }
    }

    #[test]
    fn test_emit_boxed_bridge_cmark_cases() {
        let cases = [
            (vec![("ts".into(), UTy::TextList)], UTy::Text, false),
            (vec![("xs".into(), UTy::IntList)], UTy::Int, true),
            (vec![("x".into(), UTy::Int)], UTy::Int, false),
        ];
        for (params, ret, expect_cmark) in cases {
            let sig = UnboxedSig {
                params,
                ret,
                allocates_locals: false,
            };
            let mut out = String::new();
            emit_boxed_bridge(&mut out, "f", &sig);
            assert_eq!(out.contains("prpl_arena_mark_t _cmark"), expect_cmark);
        }
    }

    #[test]
    fn test_emit_stmts_and_indent_exact() {
        let mut env =
            BTreeMap::from([("s".to_owned(), UTy::Text), ("xs".to_owned(), UTy::IntList)]);
        let sigs = BTreeMap::new();
        let mut ctx = UEmitCtx {
            sigs: &sigs,
            ret: UTy::Int,
            has_mark: false,
            tmp_id: 0,
        };
        assert_eq!(ctx.fresh("t"), "_t1");
        assert_eq!(ctx.fresh("t"), "_t2");

        let mut out = String::new();
        let stmts = vec![
            PirStmt::Let {
                name: "k".into(),
                ty: Ty::Float,
                value: PirExpr::Float(2.5),
            },
            PirStmt::Assign {
                name: "k".into(),
                op: AssignOp::Add,
                value: PirExpr::Float(1.0),
            },
            PirStmt::AssignTarget {
                target: PirExpr::Index {
                    base: Box::new(var("xs")),
                    index: Box::new(PirExpr::Int(0)),
                    ty: Ty::Int,
                },
                op: AssignOp::Set,
                value: PirExpr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(PirExpr::Int(3)),
                },
            },
            PirStmt::If {
                cond: PirExpr::Binary {
                    op: BinOp::Eq,
                    left: Box::new(var("s")),
                    right: Box::new(PirExpr::Text("x".into())),
                    ty: Ty::Bool,
                },
                then_body: vec![PirStmt::Expr(PirExpr::Binary {
                    op: BinOp::Ne,
                    left: Box::new(var("s")),
                    right: Box::new(PirExpr::Text("y".into())),
                    ty: Ty::Bool,
                })],
                else_body: vec![PirStmt::Expr(PirExpr::Bool(false))],
            },
            PirStmt::If {
                cond: PirExpr::Binary {
                    op: BinOp::Eq,
                    left: Box::new(PirExpr::Int(1)),
                    right: Box::new(PirExpr::Int(1)),
                    ty: Ty::Bool,
                },
                then_body: vec![PirStmt::Skip],
                else_body: vec![],
            },
        ];
        ctx.emit_block(&mut out, &stmts, &mut env, 1);
        for needle in [
            "    double prpl_uv_k = 2.5;",
            "    prpl_uv_k += 1.0;",
            "    prpl_uv_xs.data[INT64_C(0)] = (-(INT64_C(3)));",
            "memcmp((prpl_uv_s).ptr",
            "        (void)((!((prpl_uv_s).len",
            "    } else {\n        (void)(false);",
            "if ((bool)(((INT64_C(1)) == (INT64_C(1))))) {\n        continue;\n    }",
        ] {
            assert!(out.contains(needle), "missing `{needle}` in:\n{out}");
        }
    }

    #[test]
    fn test_emit_loops_indent_exact() {
        let mut env = BTreeMap::new();
        let sigs = BTreeMap::new();
        let mut ctx = UEmitCtx {
            sigs: &sigs,
            ret: UTy::Int,
            has_mark: false,
            tmp_id: 0,
        };
        let mut out = String::new();
        let loops = vec![
            PirStmt::ForRange {
                var: "j".into(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(2),
                body: vec![PirStmt::Skip],
            },
            PirStmt::While {
                cond: PirExpr::Bool(false),
                body: vec![PirStmt::Stop],
            },
            PirStmt::Forever {
                body: vec![PirStmt::Stop],
            },
        ];
        ctx.emit_block(&mut out, &loops, &mut env, 1);
        for needle in [
            "for (int64_t prpl_uv_j = INT64_C(0); prpl_uv_j < _ue1; ++prpl_uv_j) {\n        continue;",
            "while ((bool)(false)) {\n        break;",
            "for (;;) {\n        break;",
        ] {
            assert!(out.contains(needle), "missing `{needle}` in:\n{out}");
        }
    }

    #[test]
    fn test_emit_index_and_methods_exact() {
        let env = BTreeMap::from([
            ("s".to_owned(), UTy::Text),
            ("xs".to_owned(), UTy::IntList),
            ("ts".to_owned(), UTy::TextList),
        ]);
        let sigs = BTreeMap::new();
        let mut ctx = UEmitCtx {
            sigs: &sigs,
            ret: UTy::Int,
            has_mark: false,
            tmp_id: 0,
        };
        let text_idx = PirExpr::Index {
            base: Box::new(var("ts")),
            index: Box::new(PirExpr::Int(0)),
            ty: Ty::Text,
        };
        assert_eq!(ctx.emit_expr(&text_idx, &env).1, UTy::Text);
        let int_idx = PirExpr::Index {
            base: Box::new(var("xs")),
            index: Box::new(PirExpr::Int(0)),
            ty: Ty::Int,
        };
        assert_eq!(ctx.emit_expr(&int_idx, &env).1, UTy::Int);

        let method_checks = [
            ("text", "byte_len", vec![var("s")], ".len"),
            ("text", "byte_at", vec![var("s"), PirExpr::Int(0)], ".ptr["),
            ("bits", "and", vec![PirExpr::Int(1), PirExpr::Int(2)], "&"),
            ("bits", "or", vec![PirExpr::Int(1), PirExpr::Int(2)], "|"),
            ("bits", "xor", vec![PirExpr::Int(1), PirExpr::Int(2)], "^"),
            ("bits", "not", vec![PirExpr::Int(1)], "~"),
            ("bits", "shl", vec![PirExpr::Int(1), PirExpr::Int(2)], "<<"),
            ("bits", "shr", vec![PirExpr::Int(8), PirExpr::Int(1)], ">>"),
            (
                "bits",
                "wrap_add",
                vec![PirExpr::Int(1), PirExpr::Int(2)],
                "+",
            ),
            (
                "bits",
                "wrap_sub",
                vec![PirExpr::Int(1), PirExpr::Int(2)],
                "-",
            ),
            (
                "bits",
                "wrap_mul",
                vec![PirExpr::Int(2), PirExpr::Int(3)],
                "*",
            ),
        ];
        for (m, f, args, needle) in method_checks {
            let (code, _) = ctx.emit_expr(
                &PirExpr::MethodCall {
                    receiver: Box::new(var(m)),
                    method: f.into(),
                    args,
                    ret_ty: Ty::Int,
                },
                &env,
            );
            assert!(code.contains(needle), "{m}.{f} missing {needle}: {code}");
        }
    }
}
