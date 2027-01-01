//! Unboxed list indexing assignments and `for x in list` loops.
use super::consts::ModuleConst;
use super::{UEmitCtx, UTy, UnboxedSig, check_binary_ty, check_block, check_expr, indexed_item};
use prpl_pir::visit::{Visitor, walk_expr};
use prpl_pir::{PirExpr, PirStmt};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub(super) fn check_assign_target(
    target: &PirExpr,
    op: AssignOp,
    value: &PirExpr,
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> bool {
    let PirExpr::Index { base, index, .. } = target else {
        return false;
    };
    let PirExpr::Var(bname, _) = base.as_ref() else {
        return false;
    };
    let Some(&ty @ (UTy::IntList | UTy::FloatList | UTy::BoolList)) = env.get(bname) else {
        return false;
    };
    let Some(item) = indexed_item(ty, index, env, sigs, consts, allocs) else {
        return false;
    };
    item.accepts_assignment(op, check_expr(value, env, sigs, consts, allocs))
}

pub(super) fn unary_code(op: UnaryOp, ic: &str, it: UTy, line: usize) -> String {
    match op {
        UnaryOp::Neg if it == UTy::Int => format!("prpl_neg_i64({ic}, {line})"),
        UnaryOp::Neg => format!("(-({ic}))"),
        UnaryOp::Not => format!("(!({ic}))"),
        UnaryOp::Complement => format!("prpl_pattern(~(uint64_t)({ic}))"),
    }
}

pub(super) fn emit_len_code(code: &str, ty: UTy) -> (String, UTy) {
    if ty == UTy::Text {
        (format!("((int64_t)prpl_utf8_len(({code}).ptr))"), UTy::Int)
    } else {
        (format!("({code}).len"), UTy::Int)
    }
}

pub(super) fn read_lines_args(iter: &PirExpr) -> Option<&[PirExpr]> {
    match iter {
        PirExpr::Call { callee, args, .. }
            if callee == "read_lines" && matches!(args.len(), 1 | 3) =>
        {
            Some(args)
        }
        _ => None,
    }
}

fn read_lines_body_safe(stmts: &[PirStmt], outer_env: &BTreeMap<String, UTy>) -> bool {
    stmts.iter().all(|s| match s {
        PirStmt::Return(_) => false,
        PirStmt::Assign { name, .. } if outer_env.get(name) == Some(&UTy::Text) => false,
        PirStmt::If {
            then_body,
            else_body,
            ..
        } => {
            read_lines_body_safe(then_body, outer_env) && read_lines_body_safe(else_body, outer_env)
        }
        PirStmt::ForRange { body, .. }
        | PirStmt::ForEach { body, .. }
        | PirStmt::While { body, .. }
        | PirStmt::Forever { body } => read_lines_body_safe(body, outer_env),
        _ => true,
    })
}

pub(super) fn calls_user_fn(stmts: &[PirStmt], sigs: &BTreeMap<String, UnboxedSig>) -> bool {
    struct UserCall<'a>(&'a BTreeMap<String, UnboxedSig>);
    impl Visitor for UserCall<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::Call { callee, .. } = expr
                && self.0.contains_key(callee)
            {
                return Err(());
            }
            walk_expr(self, expr)
        }
    }
    UserCall(sigs).block(stmts).is_err()
}

pub(super) fn check_for_each(
    var: &str,
    iter: &PirExpr,
    body: &[PirStmt],
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> bool {
    if let Some(rl_args) = read_lines_args(iter) {
        let types_ok = match rl_args {
            [p] => check_expr(p, env, sigs, consts, allocs) == Some(UTy::Text),
            [p, s, t] => {
                check_expr(p, env, sigs, consts, allocs) == Some(UTy::Text)
                    && check_expr(s, env, sigs, consts, allocs) == Some(UTy::Int)
                    && check_expr(t, env, sigs, consts, allocs) == Some(UTy::Int)
            }
            _ => false,
        };
        if !types_ok || !read_lines_body_safe(body, env) {
            return false;
        }
        let mut loop_env = env.clone();
        loop_env.insert(var.to_owned(), UTy::Text);
        return check_block(body, &mut loop_env, sigs, consts, allocs);
    }
    let Some(iter_ty) = check_expr(iter, env, sigs, consts, allocs) else {
        return false;
    };
    let Some((elem_ty, _)) = iter_ty.list_accessor() else {
        return false;
    };
    let mut loop_env = env.clone();
    loop_env.insert(var.to_owned(), elem_ty);
    check_block(body, &mut loop_env, sigs, consts, allocs)
}

pub(super) fn check_loop_stmt(
    stmt: &PirStmt,
    env: &mut BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> bool {
    match stmt {
        PirStmt::ForRange {
            var,
            start,
            end,
            body,
            ..
        } => {
            let mut loop_env = env.clone();
            loop_env.insert(var.clone(), UTy::Int);
            [start, end]
                .into_iter()
                .all(|e| check_expr(e, env, sigs, consts, allocs) == Some(UTy::Int))
                && check_block(body, &mut loop_env, sigs, consts, allocs)
        }
        PirStmt::ForEach {
            pat_names,
            iter,
            body,
            cap: None,
        } => {
            matches!(pat_names.as_slice(), [var] if check_for_each(var, iter, body, env, sigs, consts, allocs))
        }
        PirStmt::While { cond, body } => {
            check_expr(cond, env, sigs, consts, allocs) == Some(UTy::Bool)
                && check_block(body, env, sigs, consts, allocs)
        }
        PirStmt::Forever { body } => check_block(body, env, sigs, consts, allocs),
        PirStmt::Let { .. }
        | PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::Assign { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::If { .. }
        | PirStmt::ForRecordList { .. }
        | PirStmt::ForEach { cap: Some(_), .. }
        | PirStmt::CapFor { .. }
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Defer(_)
        | PirStmt::Yield(_)
        | PirStmt::MemLimit { .. }
        | PirStmt::Return(_)
        | PirStmt::Print(_)
        | PirStmt::Assert { .. }
        | PirStmt::Exit(_)
        | PirStmt::Expr(_) => false,
    }
}

pub(super) fn check_ternary(
    cond: &PirExpr,
    then_expr: &PirExpr,
    else_expr: &PirExpr,
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> Option<UTy> {
    if check_expr(cond, env, sigs, consts, allocs) != Some(UTy::Bool) {
        return None;
    }
    let tt = check_expr(then_expr, env, sigs, consts, allocs)?;
    (check_expr(else_expr, env, sigs, consts, allocs) == Some(tt)).then_some(tt)
}

pub(super) fn emit_index_assignment(
    ctx: &mut UEmitCtx<'_>,
    out: &mut String,
    pad: &str,
    target: &PirExpr,
    op: AssignOp,
    value: &PirExpr,
    env: &BTreeMap<String, UTy>,
) {
    let PirExpr::Index {
        base, index, line, ..
    } = target
    else {
        return;
    };
    let PirExpr::Var(bname, _) = base.as_ref() else {
        return;
    };
    let Some(&list_ty) = env.get(bname) else {
        return;
    };
    let (ic, _) = ctx.emit_expr(index, env);
    let (vc, _) = ctx.emit_expr(value, env);
    if list_ty == UTy::BoolList {
        let _ = writeln!(
            out,
            "{pad}{{ int64_t at = pv_resolve_idx({ic}, prpl_uv_{bname}.len, {line}); if (at >= 0) prpl_uv_{bname}.values[at] = ({vc}) ? prpl_uv_{bname}.gen : 0u; }}"
        );
        return;
    }
    if op == AssignOp::Set {
        if ctx.is_index_proven_in_bounds(base, index) {
            let ptr = ctx.vec_data_ptr(bname);
            let _ = writeln!(out, "{pad}{ptr}[{ic}] = {vc};");
        } else {
            let _ = writeln!(
                out,
                "{pad}{{ int64_t at = pv_resolve_idx({ic}, prpl_uv_{bname}.len, {line}); if (at >= 0) prpl_uv_{bname}.data[at] = {vc}; }}"
            );
        }
        return;
    }
    let ptr = ctx.vec_data_ptr(bname);
    if matches!(index.as_ref(), PirExpr::Var(..)) && ctx.is_index_proven_in_bounds(base, index) {
        crate::emit_sync::emit_scalar_assignment(
            out,
            pad,
            &format!("{ptr}[{ic}]"),
            op,
            &vc,
            list_ty == UTy::IntList,
            *line,
        );
        return;
    }
    let lhs = format!("{ptr}[at]");
    let _ = writeln!(
        out,
        "{pad}{{ int64_t at = pv_resolve_idx({ic}, prpl_uv_{bname}.len, {line}); if (at >= 0) {{"
    );
    let inner_pad = format!("{pad}    ");
    crate::emit_sync::emit_scalar_assignment(
        out,
        &inner_pad,
        &lhs,
        op,
        &vc,
        list_ty == UTy::IntList,
        *line,
    );
    let _ = writeln!(out, "{pad}}} }}");
}

fn emit_int_binary_expr(
    ctx: &UEmitCtx<'_>,
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
    lc: &str,
    rc: &str,
    line: usize,
) -> Option<(String, UTy)> {
    if op == BinOp::Rem
        && let PirExpr::Int(c) = right
        && *c > 0
        && super::bounds::expr_bounds(left, &ctx.var_bounds).is_some_and(|(lo, _)| lo >= 0)
    {
        return Some((
            format!("((int64_t)((uint64_t)({lc}) % UINT64_C({c})))"),
            UTy::Int,
        ));
    }
    if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul)
        && super::bounds::arith_cannot_overflow(op, left, right, &ctx.var_bounds)
    {
        let sym = match op {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            _ => unreachable!(),
        };
        return Some((format!("(({lc}) {sym} ({rc}))"), UTy::Int));
    }
    crate::emit_sync::checked_binary_i64(op, lc, rc, line).map(|checked| (checked, UTy::Int))
}

pub(super) fn emit_binary_expr(
    ctx: &mut UEmitCtx<'_>,
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
    line: usize,
    env: &BTreeMap<String, UTy>,
) -> (String, UTy) {
    let (lc, lt) = ctx.emit_expr(left, env);
    let (rc, _) = ctx.emit_expr(right, env);
    if lt == UTy::Text && op == BinOp::Add {
        return (format!("prpl_utext_concat({lc}, {rc})"), UTy::Text);
    }
    if lt == UTy::Text && matches!(op, BinOp::Eq | BinOp::Ne) {
        let a = ctx.fresh("left");
        let b = ctx.fresh("right");
        let _ = writeln!(ctx.declarations, "    prpl_utext_t {a}, {b};");
        let eq = format!(
            "({a} = {lc}, {b} = {rc}, {a}.len == {b}.len && memcmp({a}.ptr, {b}.ptr, (size_t){a}.len) == 0)"
        );
        let out = if op == BinOp::Eq {
            eq
        } else {
            format!("(!{eq})")
        };
        return (out, UTy::Bool);
    }
    if lt == UTy::Int
        && let Some(res) = emit_int_binary_expr(ctx, op, left, right, &lc, &rc, line)
    {
        return res;
    }
    let out_t = check_binary_ty(op, lt, lt).expect(prpl_diag::driver::UNBOXED_OPERATION_TYPE);
    let ops =
        crate::emit_sync::c_infix_symbol(op).expect(prpl_diag::driver::UNBOXED_OPERATION_SYMBOL);
    (format!("(({lc}) {ops} ({rc}))"), out_t)
}

pub(super) fn check_print_parts(
    parts: &[prpl_pir::PirPrintPart],
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> bool {
    if matches!(parts, [prpl_pir::PirPrintPart::Expr(e, _)] if check_expr(e, env, sigs, consts, allocs) == Some(UTy::Int))
    {
        return true;
    }
    *allocs = true;
    !parts.is_empty()
        && parts.iter().all(|part| match part {
            prpl_pir::PirPrintPart::Lit(_) => true,
            prpl_pir::PirPrintPart::Expr(expr, _) => matches!(
                check_expr(expr, env, sigs, consts, allocs),
                Some(UTy::Int | UTy::Float | UTy::Bool | UTy::Text)
            ),
        })
}

pub(super) fn emit_print_stmt(
    ctx: &mut UEmitCtx<'_>,
    out: &mut String,
    pad: &str,
    parts: &[prpl_pir::PirPrintPart],
    env: &BTreeMap<String, UTy>,
) {
    if let [prpl_pir::PirPrintPart::Expr(value, _)] = parts {
        let (vc, vt) = ctx.emit_expr(value, env);
        if vt == UTy::Int {
            let _ = writeln!(out, "{pad}prpl_print_i64({vc});");
            return;
        }
    }
    let arr = ctx.fresh("pa");
    let n = parts.len();
    let _ = writeln!(out, "{pad}{{ prpl_val_t {arr}[{n}];");
    for (idx, part) in parts.iter().enumerate() {
        let val = match part {
            prpl_pir::PirPrintPart::Lit(s) => format!("pv_text(\"{}\")", crate::escape_c_str(s)),
            prpl_pir::PirPrintPart::Expr(e, _) => {
                let (vc, vt) = ctx.emit_expr(e, env);
                match vt {
                    UTy::Int => format!("pv_int({vc})"),
                    UTy::Float => format!("pv_float({vc})"),
                    UTy::Bool => format!("pv_bool({vc})"),
                    UTy::Text => {
                        let tmp = ctx.fresh("pt");
                        let _ = writeln!(ctx.declarations, "    prpl_utext_t {tmp};");
                        format!("({tmp} = {vc}, pv_text_n({tmp}.ptr, (size_t){tmp}.len))")
                    }
                    _ => "pv_null()".to_owned(),
                }
            }
        };
        let _ = writeln!(out, "{pad}  {arr}[{idx}] = {val};");
    }
    let _ = writeln!(out, "{pad}  pv_print_parts({n}, {arr}); }}");
}

pub(super) fn check_int_list(
    items: &[(bool, PirExpr)],
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> Option<UTy> {
    let ok = !items.is_empty()
        && items.iter().all(|(spread, e)| {
            !spread && check_expr(e, env, sigs, consts, allocs) == Some(UTy::Int)
        });
    if ok {
        *allocs = true;
        Some(UTy::IntList)
    } else {
        None
    }
}

pub(super) fn emit_int_list(
    ctx: &mut UEmitCtx<'_>,
    items: &[(bool, PirExpr)],
    env: &BTreeMap<String, UTy>,
) -> (String, UTy) {
    let elems: Vec<String> = items.iter().map(|(_, e)| ctx.emit_expr(e, env).0).collect();
    (
        format!(
            "prpl_uvec_i64_of({}, (const int64_t[]){{{}}})",
            elems.len(),
            elems.join(", ")
        ),
        UTy::IntList,
    )
}

pub(super) fn check_len_expr(
    base: &PirExpr,
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> Option<UTy> {
    let ty = check_expr(base, env, sigs, consts, allocs)?;
    (ty == UTy::Text || ty.list_accessor().is_some()).then_some(UTy::Int)
}

pub(super) fn emit_loop_stmt(
    ctx: &mut UEmitCtx<'_>,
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
        } => ctx.emit_for_range(out, var, (start, end, *inclusive), body, env, indent),
        PirStmt::ForEach {
            pat_names,
            iter,
            body,
            cap: None,
        } => {
            if let [var] = pat_names.as_slice() {
                emit_for_each(ctx, out, var, iter, body, env, indent);
            }
        }
        PirStmt::While { cond, body } => {
            let (cc, _) = ctx.emit_expr(cond, env);
            let _ = writeln!(out, "{pad}while ((bool)({cc})) {{");
            ctx.emit_block(out, body, env, indent + 1);
            let _ = writeln!(out, "{pad}}}");
        }
        PirStmt::Forever { body } => {
            let _ = writeln!(out, "{pad}for (;;) {{");
            ctx.emit_block(out, body, env, indent + 1);
            let _ = writeln!(out, "{pad}}}");
        }
        PirStmt::Let { .. }
        | PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::Assign { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::If { .. }
        | PirStmt::ForRecordList { .. }
        | PirStmt::ForEach { cap: Some(_), .. }
        | PirStmt::CapFor { .. }
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Defer(_)
        | PirStmt::Yield(_)
        | PirStmt::MemLimit { .. }
        | PirStmt::Return(_)
        | PirStmt::Print(_)
        | PirStmt::Assert { .. }
        | PirStmt::Exit(_)
        | PirStmt::Expr(_) => {}
    }
}

pub(super) fn emit_for_each(
    ctx: &mut UEmitCtx<'_>,
    out: &mut String,
    var: &str,
    iter: &PirExpr,
    body: &[PirStmt],
    env: &mut BTreeMap<String, UTy>,
    indent: usize,
) {
    let pad = "    ".repeat(indent);
    if let Some(rl_args) = read_lines_args(iter) {
        let open_call = match rl_args {
            [p] => {
                let (pc, _) = ctx.emit_expr(p, env);
                format!("prpl_uline_open(&{{rdr}}, {pc})")
            }
            [p, s, t] => {
                let (pc, _) = ctx.emit_expr(p, env);
                let (sc, _) = ctx.emit_expr(s, env);
                let (tc, _) = ctx.emit_expr(t, env);
                format!("prpl_uline_open_shard(&{{rdr}}, {pc}, {sc}, {tc})")
            }
            _ => return,
        };
        let rdr = ctx.fresh("url");
        let open_expr = open_call.replace("{rdr}", &rdr);
        let _ = writeln!(out, "{pad}{{");
        let _ = writeln!(out, "{pad}    prpl_uline_reader_t {rdr};");
        let _ = writeln!(out, "{pad}    if ({open_expr}) {{");
        let _ = writeln!(out, "{pad}        prpl_utext_t prpl_uv_{var};");
        let _ = writeln!(
            out,
            "{pad}        while (prpl_uline_next(&{rdr}, &prpl_uv_{var})) {{"
        );
        let prev = env.insert(var.to_owned(), UTy::Text);
        ctx.emit_block(out, body, env, indent + 3);
        if let Some(p) = prev {
            env.insert(var.to_owned(), p);
        } else {
            env.remove(var);
        }
        let _ = writeln!(out, "{pad}        }}");
        let _ = writeln!(out, "{pad}        prpl_uline_close(&{rdr});");
        let _ = writeln!(out, "{pad}    }}");
        let _ = writeln!(out, "{pad}}}");
        return;
    }
    let (ic, it) = ctx.emit_expr(iter, env);
    let Some((elem_ty, _)) = it.list_accessor() else {
        return;
    };
    let seq = ctx.fresh("useq");
    let idx = ctx.fresh("uidx");
    let _ = writeln!(out, "{pad}{{");
    let _ = writeln!(out, "{pad}    {} {seq} = {ic};", it.c_type());
    let _ = writeln!(
        out,
        "{pad}    for (int64_t {idx} = 0; {idx} < {seq}.len; ++{idx}) {{"
    );
    let elem_expr = if it == UTy::BoolList {
        format!("({seq}.values[{idx}] == {seq}.gen)")
    } else if it == UTy::IntList {
        format!("prpl_uvec_i64_get({seq}, {idx})")
    } else {
        format!("{seq}.data[{idx}]")
    };
    let _ = writeln!(
        out,
        "{pad}        {} prpl_uv_{var} = {elem_expr}; (void)prpl_uv_{var};",
        elem_ty.c_type()
    );
    let prev = env.insert(var.to_owned(), elem_ty);
    ctx.emit_block(out, body, env, indent + 2);
    if let Some(p) = prev {
        env.insert(var.to_owned(), p);
    } else {
        env.remove(var);
    }
    let _ = writeln!(out, "{pad}    }}\n{pad}}}");
}

pub(in crate::emit_val) fn emit_boxed_bridge(
    out: &mut String,
    name: &str,
    sig: &UnboxedSig,
    external: bool,
) {
    let storage = if external { "" } else { "static " };
    let _ = writeln!(
        out,
        "{storage}prpl_val_t prpl_fn_{name}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv) {{"
    );
    let _ = writeln!(out, "    (void)_env; (void)_argc; (void)_argv;");
    let needs_conv_mark = sig.params.iter().any(|(_, t)| {
        matches!(
            t,
            UTy::IntList | UTy::FloatList | UTy::BoolList | UTy::TextList
        )
    }) && sig.ret != UTy::Text;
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
    if needs_conv_mark && sig.ret != UTy::IntList {
        let _ = writeln!(out, "    prpl_arena_rewind(_cmark);");
    }
    let boxed = match sig.ret {
        UTy::Int => "pv_int(_ur)",
        UTy::Float => "pv_float(_ur)",
        UTy::Bool => "pv_bool(_ur)",
        UTy::Text => "pv_text_n(_ur.ptr, (size_t)_ur.len)",
        UTy::IntList => "pv_list_from_uvec_i64(_ur)",
        UTy::Void | UTy::FloatList | UTy::BoolList | UTy::TextList => "pv_null()",
    };
    let _ = writeln!(out, "    return {boxed};\n}}");
}

struct UsesVar<'a>(&'a str);

impl Visitor for UsesVar<'_> {
    type Break = ();

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        if matches!(expr, PirExpr::Var(n, _) if n == self.0) {
            return Err(());
        }
        walk_expr(self, expr)
    }
}

fn split_linear_index<'a>(index: &'a PirExpr, var: &str) -> Option<&'a PirExpr> {
    let PirExpr::Binary {
        op: BinOp::Add,
        left,
        right,
        ..
    } = index
    else {
        return None;
    };
    if matches!(right.as_ref(), PirExpr::Var(v, _) if v == var) && UsesVar(var).expr(left).is_ok() {
        return Some(left);
    }
    if matches!(left.as_ref(), PirExpr::Var(v, _) if v == var) && UsesVar(var).expr(right).is_ok() {
        return Some(right);
    }
    None
}

struct FmaKernel<'a> {
    dst: &'a str,
    dst_row: &'a PirExpr,
    src: &'a str,
    src_row: &'a PirExpr,
    scale: &'a PirExpr,
}

fn match_fma_kernel<'a>(
    var: &str,
    body: &'a [PirStmt],
    env: &BTreeMap<String, UTy>,
) -> Option<FmaKernel<'a>> {
    let [
        PirStmt::AssignTarget {
            target:
                PirExpr::Index {
                    base: cb,
                    index: ci,
                    ..
                },
            op: AssignOp::Add,
            value:
                PirExpr::Binary {
                    op: BinOp::Mul,
                    left,
                    right,
                    ..
                },
            ..
        },
    ] = body
    else {
        return None;
    };
    let PirExpr::Var(dst, _) = cb.as_ref() else {
        return None;
    };
    if env.get(dst) != Some(&UTy::FloatList) {
        return None;
    }
    let dst_row = split_linear_index(ci, var)?;
    let (scale, vec_expr) = if UsesVar(var).expr(left).is_ok() {
        (left.as_ref(), right.as_ref())
    } else if UsesVar(var).expr(right).is_ok() {
        (right.as_ref(), left.as_ref())
    } else {
        return None;
    };
    let PirExpr::Index {
        base: sb,
        index: si,
        ..
    } = vec_expr
    else {
        return None;
    };
    let PirExpr::Var(src, _) = sb.as_ref() else {
        return None;
    };
    if env.get(src) != Some(&UTy::FloatList) {
        return None;
    }
    let src_row = split_linear_index(si, var)?;
    Some(FmaKernel {
        dst,
        dst_row,
        src,
        src_row,
        scale,
    })
}

/// Emit a range-guarded, `restrict`-qualified DAXPY/FMA micro-kernel for unit-stride
/// `c[row_c + j] += alpha * b[row_b + j]` loops, with exact checked fallback on OOB.
#[allow(clippy::too_many_arguments)]
pub(super) fn try_emit_fma_for_range(
    ctx: &mut UEmitCtx<'_>,
    out: &mut String,
    var: &str,
    start: &PirExpr,
    end: &PirExpr,
    body: &[PirStmt],
    env: &mut BTreeMap<String, UTy>,
    indent: usize,
) -> bool {
    let Some(k) = match_fma_kernel(var, body, env) else {
        return false;
    };
    let pad = "    ".repeat(indent);
    let (sc, _) = ctx.emit_expr(start, env);
    let (ec, _) = ctx.emit_expr(end, env);
    let (rc, _) = ctx.emit_expr(k.dst_row, env);
    let (rb, _) = ctx.emit_expr(k.src_row, env);
    let (ac, _) = ctx.emit_expr(k.scale, env);
    let (f, l, drow, srow, alpha) = (
        ctx.fresh("ff"),
        ctx.fresh("fl"),
        ctx.fresh("rc"),
        ctx.fresh("rb"),
        ctx.fresh("al"),
    );
    let _ = writeln!(out, "{pad}{{");
    let _ = writeln!(
        out,
        "{pad}    int64_t {f} = ({sc}), {l} = ({ec});\n{pad}    int64_t {drow} = ({rc}), {srow} = ({rb});"
    );
    let _ = writeln!(
        out,
        "{pad}    if ({f} >= 0 && {l} >= {f} && {drow} >= 0 && {drow} <= prpl_uv_{dst}.len - {l} && {srow} >= 0 && {srow} <= prpl_uv_{src}.len - {l}) {{",
        dst = k.dst,
        src = k.src
    );
    let _ = writeln!(out, "{pad}        double {alpha} = ({ac});");
    let _ = writeln!(
        out,
        "{pad}        double *_dc = prpl_uv_{dst}.data + {drow};\n{pad}        const double *_db = prpl_uv_{src}.data + {srow};",
        dst = k.dst,
        src = k.src
    );
    let _ = writeln!(
        out,
        "{pad}        if (_dc + {l} <= _db || _db + {l} <= _dc) {{\n{pad}            double * restrict _rdc = _dc;\n{pad}            const double * restrict _rdb = _db;\n{pad}            for (int64_t prpl_uv_{var} = {f}; prpl_uv_{var} < {l}; ++prpl_uv_{var}) _rdc[prpl_uv_{var}] += {alpha} * _rdb[prpl_uv_{var}];\n{pad}        }} else {{\n{pad}            for (int64_t prpl_uv_{var} = {f}; prpl_uv_{var} < {l}; ++prpl_uv_{var}) _dc[prpl_uv_{var}] += {alpha} * _db[prpl_uv_{var}];\n{pad}        }}"
    );
    let _ = writeln!(out, "{pad}    }} else {{");
    let head = crate::range::header(&format!("prpl_uv_{var}"), &f, &l, false, "");
    let _ = writeln!(out, "{pad}        {head}");
    let prev = env.insert(var.to_owned(), UTy::Int);
    ctx.emit_block(out, body, env, indent + 3);
    if let Some(p) = prev {
        env.insert(var.to_owned(), p);
    } else {
        env.remove(var);
    }
    let _ = writeln!(out, "{pad}        }}\n{pad}    }}\n{pad}}}");
    true
}

pub(super) fn emit_index_expr(
    ctx: &mut UEmitCtx<'_>,
    base: &PirExpr,
    index: &PirExpr,
    line: usize,
    env: &BTreeMap<String, UTy>,
) -> (String, UTy) {
    let (bc, bt) = ctx.emit_expr(base, env);
    let (ic, _) = ctx.emit_expr(index, env);
    let (et, get) = bt
        .list_accessor()
        .expect("unboxed index has a checked list type");
    if matches!(bt, UTy::IntList | UTy::FloatList) && ctx.is_index_proven_in_bounds(base, index) {
        if let PirExpr::Var(bname, _) = base {
            if !env.contains_key(bname)
                && let Some(direct) = ctx
                    .module_consts
                    .get(bname)
                    .and_then(|mc| mc.emit_unchecked_index(bname, &ic))
            {
                return direct;
            }
            let ptr = ctx.vec_data_ptr(bname);
            if bt == UTy::IntList && !ptr.starts_with("prpl_ud_") {
                (format!("prpl_uvec_i64_get({bc}, {ic})"), et)
            } else {
                (format!("{ptr}[{ic}]"), et)
            }
        } else if bt == UTy::IntList {
            (format!("prpl_uvec_i64_get({bc}, {ic})"), et)
        } else {
            (format!("({bc}).data[{ic}]"), et)
        }
    } else {
        (format!("{get}({bc}, {ic}, {line})"), et)
    }
}

/// True when `body` writes to an element of `arr` via `arr[i] = ...`.
pub(super) fn body_writes_index(stmts: &[PirStmt], arr: &str) -> bool {
    struct WriteFinder<'a>(&'a str);
    impl Visitor for WriteFinder<'_> {
        type Break = ();
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            if let PirStmt::AssignTarget {
                target: PirExpr::Index { base, .. },
                ..
            } = stmt
                && matches!(base.as_ref(), PirExpr::Var(name, _) if name == self.0)
            {
                return Err(());
            }
            prpl_pir::visit::walk_stmt(self, stmt)
        }
    }
    WriteFinder(arr).block(stmts).is_err()
}

/// True when `body` passes `arr` to any `mut` parameter of an unboxed callee.
pub(super) fn body_passes_mut(
    stmts: &[PirStmt],
    arr: &str,
    sigs: &BTreeMap<String, UnboxedSig>,
) -> bool {
    struct MutCallFinder<'a>(&'a str, &'a BTreeMap<String, UnboxedSig>);
    impl Visitor for MutCallFinder<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::Call { callee, args, .. } = expr
                && let Some(sig) = self.1.get(callee)
                && args.iter().enumerate().any(|(idx, arg)| {
                    sig.mut_params.get(idx).copied().unwrap_or(false)
                        && matches!(arg, PirExpr::Var(name, _) if name == self.0)
                })
            {
                return Err(());
            }
            walk_expr(self, expr)
        }
    }
    MutCallFinder(arr, sigs).block(stmts).is_err()
}

/// True when `body` contains a `for i in 0..a.len { total += a[i] * b[i] }` integer dot loop
/// that benefits from the AVX-512 `signed_bytes` packed reduction in the value emitter.
pub(super) fn has_packed_int_dot(stmts: &[PirStmt]) -> bool {
    stmts.iter().any(|s| match s {
        PirStmt::ForRange { body, .. } => body.iter().any(|inner| {
            matches!(
                inner,
                PirStmt::Assign {
                    op: AssignOp::Add,
                    ty: prpl_types::Ty::Int,
                    value: PirExpr::Binary {
                        op: BinOp::Mul,
                        left,
                        right,
                        ..
                    },
                    ..
                } if matches!(left.as_ref(), PirExpr::Index { .. })
                    && matches!(right.as_ref(), PirExpr::Index { .. })
            )
        }),
        PirStmt::Let { .. }
        | PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::Assign { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::If { .. }
        | PirStmt::ForRecordList { .. }
        | PirStmt::ForEach { .. }
        | PirStmt::While { .. }
        | PirStmt::Forever { .. }
        | PirStmt::CapFor { .. }
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Defer(_)
        | PirStmt::Yield(_)
        | PirStmt::MemLimit { .. }
        | PirStmt::Return(_)
        | PirStmt::Print(_)
        | PirStmt::Assert { .. }
        | PirStmt::Exit(_)
        | PirStmt::Expr(_) => false,
    })
}

#[cfg(test)]
#[path = "lists_tests.rs"]
mod list_mutation_tests;
