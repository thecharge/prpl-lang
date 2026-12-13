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
