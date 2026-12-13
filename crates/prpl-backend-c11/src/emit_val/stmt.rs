//! Statement, loop, defer, pattern-binding, and control-flow lowering for `ValEmitter`.

use super::ValEmitter;
use super::helpers::body_retains_loop_alloc;
use crate::escape_c_str;
use prpl_check::Ty;
use prpl_pir::{
    PirExpr, PirIsTarget, PirListPatItem, PirPattern, PirPrintPart, PirRecPatField, PirStmt,
};
use prpl_syntax::ast::AssignOp;
use std::collections::BTreeSet;
use std::fmt::Write as _;

#[derive(Clone, Copy)]
struct BlockCtx<'a> {
    pad: &'a str,
    indent: usize,
    in_fn: bool,
}

fn emit_exit_stmt(out: &mut String, pad: &str, msg: Option<&str>) {
    if let Some(m) = msg {
        let _ = writeln!(
            out,
            "{pad}fprintf(stderr, \"%s\\n\", \"{}\");",
            escape_c_str(m)
        );
        let _ = writeln!(out, "{pad}exit(1);");
    } else {
        let _ = writeln!(out, "{pad}exit(0);");
    }
}

impl ValEmitter<'_> {
    pub(super) fn emit_block(
        &mut self,
        out: &mut String,
        stmts: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
        let pad = "    ".repeat(indent);
        let defers: Vec<&PirExpr> = stmts
            .iter()
            .filter_map(|s| match s {
                PirStmt::Defer(e) => Some(e),
                _ => None,
            })
            .collect();
        if defers.is_empty() {
            if stmts.is_empty() {
                return;
            }
            let ulbl = self.fresh("wu");
            for stmt in stmts {
                match stmt {
                    PirStmt::Return(opt) => {
                        self.emit_return_with_defers(out, &pad, opt.as_ref(), in_fn);
                    }
                    other => self.emit_stmt(out, other, indent, in_fn),
                }
                let _ = writeln!(
                    out,
                    "#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n{pad}if (g_prpl_in_fault) goto {ulbl};\n#endif"
                );
            }
            let _ = writeln!(
                out,
                "#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n{ulbl}: (void)0;\n#endif"
            );
            return;
        }

        let uf = self.fresh("uf");
        let ulbl = self.fresh("wu");
        let _ = writeln!(out, "{pad}prpl_unwind_frame_t {uf};");
        let _ = writeln!(out, "{pad}memset(&{uf}, 0, sizeof({uf}));");
        let _ = writeln!(out, "{pad}{uf}.prev = g_prpl_unwind;");
        let _ = writeln!(out, "{pad}g_prpl_unwind = &{uf};");
        let _ = writeln!(out, "{pad}if (setjmp({uf}.jb) == 0) {{");
        let ip = format!("{pad}    ");
        let owned_defers: Vec<PirExpr> = defers.iter().map(|e| (*e).clone()).collect();
        self.active_defers.push((uf.clone(), owned_defers));
        let mut defer_bit = 0usize;
        for stmt in stmts {
            match stmt {
                PirStmt::Defer(_) => {
                    let _ = writeln!(out, "{ip}{uf}.defer_mask |= (1ULL << {defer_bit}U);");
                    defer_bit += 1;
                }
                PirStmt::Return(opt) => {
                    self.emit_return_with_defers(out, &ip, opt.as_ref(), in_fn);
                }
                other => self.emit_stmt(out, other, indent + 1, in_fn),
            }
            let _ = writeln!(
                out,
                "#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n{ip}if (g_prpl_in_fault) goto {ulbl};\n#endif"
            );
        }
        self.active_defers.pop();
        let _ = writeln!(out, "{pad}}}");
        let _ = writeln!(
            out,
            "#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n{ulbl}: (void)0;\n#endif"
        );
        let _ = writeln!(out, "{pad}g_prpl_unwind = {uf}.prev;");
        self.emit_defer_mask_unwind(out, &pad, &uf, &defers);
        let _ = writeln!(out, "{pad}if (g_prpl_in_fault) prpl_rethrow_fault();");
    }

    pub(super) fn emit_defer_mask_unwind(
        &mut self,
        out: &mut String,
        pad: &str,
        uf: &str,
        defers: &[&PirExpr],
    ) {
        let saved = self.fresh("df");
        let bitv = self.fresh("db");
        let _ = writeln!(out, "{pad}bool {saved} = g_prpl_in_fault;");
        let _ = writeln!(out, "{pad}g_prpl_in_fault = false;");
        let _ = writeln!(out, "{pad}for (int {bitv} = 63; {bitv} >= 0; --{bitv}) {{");
        let _ = writeln!(
            out,
            "{pad}    if (({uf}.defer_mask & (1ULL << (unsigned){bitv})) != 0ULL) {{"
        );
        let _ = writeln!(
            out,
            "{pad}        {uf}.defer_mask &= ~(1ULL << (unsigned){bitv});"
        );
        let _ = writeln!(out, "{pad}        switch ({bitv}) {{");
        let apad = format!("{pad}                ");
        for (idx, dexpr) in defers.iter().enumerate() {
            let _ = writeln!(out, "{pad}            case {idx}: {{");
            self.emit_defer_action(out, dexpr, &apad);
            let _ = writeln!(out, "{pad}                break;\n{pad}            }}");
        }
        let _ = writeln!(
            out,
            "{pad}            default: break;\n{pad}        }}\n{pad}    }}\n{pad}}}\n{pad}g_prpl_in_fault = {saved};"
        );
    }

    pub(crate) fn emit_defer_action(&mut self, out: &mut String, expr: &PirExpr, pad: &str) {
        if let PirExpr::Call { callee, args, .. } = expr
            && callee == "print"
        {
            if args.is_empty() {
                let _ = writeln!(out, "{pad}printf(\"\\n\");");
            } else {
                let arr = self.fresh("dp");
                let vals: Vec<String> = args.iter().map(|a| self.emit_expr(out, a, pad)).collect();
                let n = vals.len();
                let _ = writeln!(
                    out,
                    "{pad}prpl_val_t {arr}[{n}] = {{ {} }};",
                    vals.join(", ")
                );
                let _ = writeln!(out, "{pad}pv_print_parts({n}, {arr});");
            }
            return;
        }
        let v = self.emit_expr(out, expr, pad);
        let _ = writeln!(out, "{pad}(void)({v});");
    }

    pub(crate) fn emit_stmt(
        &mut self,
        out: &mut String,
        stmt: &PirStmt,
        indent: usize,
        in_fn: bool,
    ) {
        let pad = "    ".repeat(indent);
        match stmt {
            PirStmt::Let { name, ty, value } => self.emit_let(out, &pad, name, ty, value),
            PirStmt::LetPattern { pattern, value, .. } => {
                let rv = self.emit_expr(out, value, &pad);
                let tmp = self.fresh("pat");
                let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {rv};");
                self.emit_bind_pattern(out, &pad, pattern, &tmp);
            }
            PirStmt::LoadCsv {
                var_name,
                record_name,
                path,
                exit_msg,
            } => self.emit_load_csv(out, &pad, var_name, record_name, path, exit_msg),
            PirStmt::Assign { name, op, value } => self.emit_assign(out, &pad, name, *op, value),
            PirStmt::AssignTarget { target, op, value } => {
                self.emit_assign_target(out, &pad, target, *op, value);
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => self.emit_if(
                out,
                BlockCtx {
                    pad: &pad,
                    indent,
                    in_fn,
                },
                cond,
                then_body,
                else_body,
            ),
            PirStmt::ForRange { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::ForEach { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::MemLimit { .. } => self.emit_loop_stmt(out, stmt, indent, in_fn),
            PirStmt::Skip => {
                let _ = writeln!(out, "{pad}continue;");
            }
            PirStmt::Stop => {
                let _ = writeln!(out, "{pad}break;");
            }
            PirStmt::Print(parts) => self.emit_print_stmt(out, &pad, parts),
            PirStmt::Assert {
                cond,
                message,
                line,
            } => {
                let cv = self.emit_expr(out, cond, &pad);
                let _ = writeln!(
                    out,
                    "{pad}if (!pv_truthy({cv})) prpl_fault(\"F001\", \"assert failed: {}\", {line});",
                    escape_c_str(message)
                );
            }
            PirStmt::Exit(msg) => emit_exit_stmt(out, &pad, msg.as_deref()),
            PirStmt::Expr(e) => {
                let v = self.emit_expr(out, e, &pad);
                let tmp = self.fresh("ex");
                let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {v};");
                let _ = writeln!(
                    out,
                    "{pad}if ({tmp}.tag == PV_STREAM && {tmp}.as.stream) {{ prpl_val_t _ig; while (pv_stream_next({tmp}.as.stream, &_ig)) {{}} }}"
                );
            }
            PirStmt::Yield(e) => {
                if let Some(target) = self.yield_target.clone() {
                    let yv = self.emit_expr(out, e, &pad);
                    let _ = writeln!(out, "{pad}pv_list_push_mut({target}.as.list, {yv});");
                }
            }
            PirStmt::Defer(_) | PirStmt::Return(_) => {}
        }
    }

    fn emit_load_csv(
        &mut self,
        out: &mut String,
        pad: &str,
        var_name: &str,
        record_name: &str,
        path: &str,
        exit_msg: &str,
    ) {
        self.declare_var(var_name);
        let _ = writeln!(
            out,
            "{pad}prpl_val_t prpl_v_{var_name} = pv_load_csv_{record_name}(\"{}\");",
            escape_c_str(path)
        );
        let _ = writeln!(
            out,
            "{pad}if (prpl_v_{var_name}.tag == PV_ERR) {{ fprintf(stderr, \"%s\\n\", \"{}\"); exit(1); }}",
            escape_c_str(exit_msg)
        );
    }

    fn emit_print_stmt(&mut self, out: &mut String, pad: &str, parts: &[PirPrintPart]) {
        let arr = self.fresh("pr");
        let mut elems = Vec::with_capacity(parts.len());
        for p in parts {
            match p {
                PirPrintPart::Lit(s) => elems.push(format!("pv_text(\"{}\")", escape_c_str(s))),
                PirPrintPart::Expr(e, _) => elems.push(self.emit_expr(out, e, pad)),
            }
        }
        let n = elems.len();
        if n == 0 {
            let _ = writeln!(out, "{pad}printf(\"\\n\");");
        } else {
            let _ = writeln!(
                out,
                "{pad}prpl_val_t {arr}[{n}] = {{ {} }};",
                elems.join(", ")
            );
            let _ = writeln!(out, "{pad}pv_print_parts({n}, {arr});");
        }
    }

    fn emit_loop_stmt(&mut self, out: &mut String, stmt: &PirStmt, indent: usize, in_fn: bool) {
        let pad = "    ".repeat(indent);
        let bctx = BlockCtx {
            pad: &pad,
            indent,
            in_fn,
        };
        match stmt {
            PirStmt::ForRange {
                var,
                start,
                end,
                body,
            } => self.emit_for_range(out, bctx, var, (start, end), body),
            PirStmt::CapFor {
                var,
                start,
                end,
                cap,
                body,
            } => self.emit_cap_for(out, bctx, var, (start, end), *cap, body),
            PirStmt::ForRecordList {
                var,
                list_var,
                body,
                ..
            } => {
                let lv = self.var_ref(list_var);
                let iv = self.fresh("i");
                let _ = writeln!(
                    out,
                    "{pad}if (({lv}).tag == PV_LIST && ({lv}).as.list) for (int64_t {iv} = 0; {iv} < ({lv}).as.list->len; ++{iv}) {{"
                );
                let _ = writeln!(
                    out,
                    "{pad}    prpl_val_t prpl_v_{var} = ({lv}).as.list->items[{iv}];"
                );
                self.push_scope_var(var);
                self.emit_block(out, body, indent + 1, in_fn);
                self.local_vars.pop();
                let _ = writeln!(out, "{pad}}}");
            }
            PirStmt::ForEach {
                pat_names,
                iter,
                body,
                ..
            } => self.emit_for_each(out, bctx, pat_names, iter, body),
            PirStmt::While { cond, body } => {
                self.emit_while_or_forever(out, &pad, Some(cond), body, indent, in_fn);
            }
            PirStmt::Forever { body } => {
                self.emit_while_or_forever(out, &pad, None, body, indent, in_fn);
            }
            PirStmt::MemLimit { limit_bytes, body } => {
                self.emit_mem_limit_stmt(out, &pad, *limit_bytes, body, indent, in_fn);
            }
            _ => {}
        }
    }

    fn emit_while_or_forever(
        &mut self,
        out: &mut String,
        pad: &str,
        cond: Option<&PirExpr>,
        body: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
        let release_temp = !body_retains_loop_alloc(self.module, body);
        let mark = self.fresh("lmark");
        if release_temp {
            let _ = writeln!(out, "{pad}prpl_arena_mark_t {mark} = prpl_arena_save();");
        }
        let _ = writeln!(out, "{pad}for (;;) {{");
        let cpad = format!("{pad}    ");
        if release_temp {
            let _ = writeln!(out, "{cpad}prpl_arena_rewind({mark});");
        }
        if let Some(c) = cond {
            let cv = self.emit_expr(out, c, &cpad);
            let _ = writeln!(out, "{cpad}if (!pv_truthy({cv})) break;");
        }
        self.local_vars.push(BTreeSet::new());
        self.emit_block(out, body, indent + 1, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}}}");
        if release_temp {
            let _ = writeln!(out, "{pad}prpl_arena_rewind({mark});");
        }
    }

    fn emit_mem_limit_stmt(
        &mut self,
        out: &mut String,
        pad: &str,
        limit_bytes: u64,
        body: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
        let mb = self.fresh("mb");
        let mmark = self.fresh("mmark");
        let _ = writeln!(out, "{pad}{{");
        let _ = writeln!(out, "{pad}    prpl_mem_budget_t {mb};");
        let _ = writeln!(out, "{pad}    memset(&{mb}, 0, sizeof({mb}));");
        let _ = writeln!(out, "{pad}    {mb}.limit = (int64_t){limit_bytes}LL;");
        let _ = writeln!(
            out,
            "{pad}    if (g_prpl_global_budget >= 0 && {mb}.limit > g_prpl_global_budget) {mb}.limit = g_prpl_global_budget;"
        );
        let _ = writeln!(out, "{pad}    {mb}.prev = g_prpl_mem;");
        let _ = writeln!(out, "{pad}    g_prpl_mem = &{mb};");
        let _ = writeln!(
            out,
            "{pad}    prpl_arena_mark_t {mmark} = prpl_arena_save();"
        );
        self.local_vars.push(BTreeSet::new());
        self.emit_block(out, body, indent + 1, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}    prpl_arena_rewind({mmark});");
        let _ = writeln!(out, "{pad}    g_prpl_mem = {mb}.prev;");
        let _ = writeln!(out, "{pad}}}");
    }

    fn emit_for_range(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        var: &str,
        (start, end): (&PirExpr, &PirExpr),
        body: &[PirStmt],
    ) {
        let BlockCtx { pad, indent, in_fn } = ctx;
        let sv = self.emit_expr(out, start, pad);
        let ev = self.emit_expr(out, end, pad);
        let hi = self.fresh("end");
        let iv = self.fresh("idx");
        let release_temp = !body_retains_loop_alloc(self.module, body);
        let snap = self.fresh("rsnap");
        let amark = self.fresh("amark");
        let _ = writeln!(out, "{pad}int64_t {hi} = ({ev}).as.i;");
        if release_temp {
            let _ = writeln!(
                out,
                "{pad}int64_t {snap} = g_prpl_mem ? g_prpl_mem->used : 0;"
            );
            let _ = writeln!(out, "{pad}prpl_arena_mark_t {amark} = prpl_arena_save();");
        }
        let _ = writeln!(
            out,
            "{pad}for (int64_t {iv} = ({sv}).as.i; {iv} < {hi}; ++{iv}) {{"
        );
        if release_temp {
            let _ = writeln!(out, "{pad}    prpl_arena_rewind({amark});");
            let _ = writeln!(
                out,
                "{pad}    if (g_prpl_mem && g_prpl_mem->used > {snap}) pv_mem_release(g_prpl_mem->used - {snap});"
            );
        }
        let _ = writeln!(out, "{pad}    prpl_val_t prpl_v_{var} = pv_int({iv});");
        let _ = writeln!(out, "{pad}    (void)prpl_v_{var};");
        self.push_scope_var(var);
        self.emit_block(out, body, indent + 1, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}}}");
        if release_temp {
            let _ = writeln!(out, "{pad}prpl_arena_rewind({amark});");
            let _ = writeln!(
                out,
                "{pad}if (g_prpl_mem && g_prpl_mem->used > {snap}) pv_mem_release(g_prpl_mem->used - {snap});"
            );
        }
    }

    fn emit_cap_for(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        var: &str,
        (start, end): (&PirExpr, &PirExpr),
        cap: usize,
        body: &[PirStmt],
    ) {
        if cap != 1
            && let Some(target_var) = self.yield_target.clone()
            && let [PirStmt::Yield(yield_expr)] = body
            && self.is_parallel_safe_yield(yield_expr)
        {
            self.emit_cap_for_parallel(out, ctx, var, (start, end), cap, yield_expr, &target_var);
            return;
        }
        self.emit_cap_for_sequential(out, ctx, var, (start, end), cap, body);
    }

    fn is_parallel_safe_yield(&self, expr: &PirExpr) -> bool {
        if let PirExpr::Call { callee, .. } = expr
            && let Some(sig) = self.unboxed_sigs.get(callee)
        {
            return matches!(
                sig.ret,
                super::unboxed::UTy::Int | super::unboxed::UTy::Float | super::unboxed::UTy::Bool
            );
        }
        false
    }

    fn collect_expr_vars(expr: &PirExpr, out: &mut BTreeSet<String>) {
        match expr {
            PirExpr::Var(n, _) => {
                out.insert(n.clone());
            }
            PirExpr::Unary { expr: inner, .. } | PirExpr::Spread(inner) => {
                Self::collect_expr_vars(inner, out);
            }
            PirExpr::Binary { left, right, .. }
            | PirExpr::Index {
                base: left,
                index: right,
                ..
            } => {
                Self::collect_expr_vars(left, out);
                Self::collect_expr_vars(right, out);
            }
            PirExpr::Call { args, .. } => {
                for a in args {
                    Self::collect_expr_vars(a, out);
                }
            }
            PirExpr::MethodCall { receiver, args, .. } => {
                Self::collect_expr_vars(receiver, out);
                for a in args {
                    Self::collect_expr_vars(a, out);
                }
            }
            _ => {}
        }
    }

    fn hoist_cap_parallel_worker(
        &mut self,
        wid: &str,
        var: &str,
        captures: &[String],
        yield_expr: &PirExpr,
    ) {
        let mut h = String::new();
        let _ = writeln!(
            h,
            "#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)"
        );
        let _ = writeln!(h, "typedef struct {{");
        let _ = writeln!(h, "    int64_t lo;\n    int64_t hi;");
        let _ = writeln!(h, "    _Atomic int64_t cursor;\n    prpl_val_t *slots;");
        for c in captures {
            let _ = writeln!(h, "    prpl_val_t cap_{c};");
        }
        let _ = writeln!(
            h,
            "    _Atomic int faulted;\n    const char *fault_code;\n    char fault_msg[256];\n    int fault_line;\n}} {wid}_ctx_t;"
        );
        let _ = writeln!(
            h,
            "static void {wid}_run({wid}_ctx_t *_ctx, bool _cleanup_tls) {{"
        );
        let _ = writeln!(h, "    if (_cleanup_tls) g_prpl_is_worker_thread = true;");
        for c in captures {
            let _ = writeln!(
                h,
                "    prpl_val_t prpl_v_{c} = _ctx->cap_{c}; (void)prpl_v_{c};"
            );
        }
        let _ = writeln!(
            h,
            "    for (;;) {{\n        int64_t _wi = atomic_fetch_add_explicit(&_ctx->cursor, 1, memory_order_relaxed);\n        if (_wi >= _ctx->hi) break;\n        if (atomic_load_explicit(&_ctx->faulted, memory_order_relaxed)) break;\n        prpl_unwind_frame_t _wuf;\n        memset(&_wuf, 0, sizeof(_wuf));\n        _wuf.prev = g_prpl_unwind;\n        g_prpl_unwind = &_wuf;\n        if (setjmp(_wuf.jb) == 0) {{\n            prpl_val_t prpl_v_{var} = pv_int(_wi); (void)prpl_v_{var};"
        );
        let saved_locals = std::mem::take(&mut self.local_vars);
        let saved_muts = std::mem::take(&mut self.mut_ref_vars);
        let mut wlocals: BTreeSet<String> = captures.iter().cloned().collect();
        wlocals.insert(var.to_owned());
        self.local_vars = vec![wlocals];
        let ye_c = self.emit_expr(&mut h, yield_expr, "            ");
        self.local_vars = saved_locals;
        self.mut_ref_vars = saved_muts;
        let _ = writeln!(
            h,
            "            _ctx->slots[_wi - _ctx->lo] = {ye_c};\n        }}\n        g_prpl_unwind = _wuf.prev;\n        if (g_prpl_in_fault) {{\n            if (atomic_exchange(&_ctx->faulted, 1) == 0) {{\n                _ctx->fault_code = g_prpl_fault_code;\n                memcpy(_ctx->fault_msg, g_prpl_fault_msg, sizeof(_ctx->fault_msg));\n                _ctx->fault_line = g_prpl_fault_line;\n            }}\n            g_prpl_in_fault = false;\n            break;\n        }}\n    }}\n    if (_cleanup_tls) prpl_rt_thread_cleanup();\n}}\nstatic void *{wid}_entry(void *_arg) {{ {wid}_run(({wid}_ctx_t *)_arg, true); return NULL; }}\n#endif\n"
        );
        self.hoisted_lambdas.push_str(&h);
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_cap_for_parallel(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        var: &str,
        (start, end): (&PirExpr, &PirExpr),
        cap: usize,
        yield_expr: &PirExpr,
        target_var: &str,
    ) {
        let BlockCtx { pad, indent, in_fn } = ctx;
        let sv = self.emit_expr(out, start, pad);
        let ev = self.emit_expr(out, end, pad);
        let lo = self.fresh("clo");
        let hi = self.fresh("chi");
        let cnt = self.fresh("ccnt");
        let wid = self.fresh("capw");

        let mut referenced = BTreeSet::new();
        Self::collect_expr_vars(yield_expr, &mut referenced);
        referenced.remove(var);
        let captures: Vec<String> = referenced
            .into_iter()
            .filter(|n| self.is_any_local(n))
            .collect();
        self.hoist_cap_parallel_worker(&wid, var, &captures, yield_expr);

        let max_t = if cap == 0 {
            "((int64_t)sysconf(_SC_NPROCESSORS_ONLN) > 0 ? (int64_t)sysconf(_SC_NPROCESSORS_ONLN) : 4)".to_owned()
        } else {
            format!("INT64_C({cap})")
        };
        let _ = writeln!(
            out,
            "#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)\n{pad}int64_t {lo} = ({sv}).as.i;\n{pad}int64_t {hi} = ({ev}).as.i;\n{pad}int64_t {cnt} = ({hi} > {lo}) ? ({hi} - {lo}) : 0;\n{pad}if ({cnt} > 0) {{\n{pad}    {wid}_ctx_t {wid}_c;\n{pad}    memset(&{wid}_c, 0, sizeof({wid}_c));\n{pad}    {wid}_c.lo = {lo};\n{pad}    {wid}_c.hi = {hi};\n{pad}    atomic_init(&{wid}_c.cursor, {lo});\n{pad}    atomic_init(&{wid}_c.faulted, 0);\n{pad}    {wid}_c.slots = (prpl_val_t *)calloc((size_t){cnt}, sizeof(prpl_val_t));"
        );
        for c in &captures {
            let vr = self.var_ref(c);
            let _ = writeln!(out, "{pad}    {wid}_c.cap_{c} = {vr};");
        }
        let _ = writeln!(
            out,
            "{pad}    int64_t {wid}_nt = {max_t};\n{pad}    if ({wid}_nt > {cnt}) {wid}_nt = {cnt};\n{pad}    if ({wid}_nt > 64) {wid}_nt = 64;\n{pad}    if ({wid}_nt < 1) {wid}_nt = 1;\n{pad}    pthread_t {wid}_th[64];\n{pad}    for (int64_t _ti = 0; _ti < {wid}_nt - 1; ++_ti) pthread_create(&{wid}_th[_ti], NULL, {wid}_entry, &{wid}_c);\n{pad}    {wid}_run(&{wid}_c, false);\n{pad}    for (int64_t _ti = 0; _ti < {wid}_nt - 1; ++_ti) pthread_join({wid}_th[_ti], NULL);\n{pad}    if (atomic_load(&{wid}_c.faulted)) {{\n{pad}        g_prpl_in_fault = true; g_prpl_fault_code = {wid}_c.fault_code; memcpy(g_prpl_fault_msg, {wid}_c.fault_msg, sizeof(g_prpl_fault_msg)); g_prpl_fault_line = {wid}_c.fault_line;\n{pad}        free({wid}_c.slots);\n{pad}        prpl_rethrow_fault();\n{pad}    }} else {{\n{pad}        for (int64_t _ri = 0; _ri < {cnt}; ++_ri) pv_list_push_mut({target_var}.as.list, {wid}_c.slots[_ri]);\n{pad}        free({wid}_c.slots);\n{pad}    }}\n{pad}}}\n#else"
        );
        let fallback_body = [PirStmt::Yield(yield_expr.clone())];
        self.emit_cap_for_sequential(
            out,
            BlockCtx { pad, indent, in_fn },
            var,
            (start, end),
            cap,
            &fallback_body,
        );
        let _ = writeln!(out, "#endif");
    }

    fn emit_cap_for_sequential(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        var: &str,
        (start, end): (&PirExpr, &PirExpr),
        cap: usize,
        body: &[PirStmt],
    ) {
        let BlockCtx { pad, indent, in_fn } = ctx;
        let sv = self.emit_expr(out, start, pad);
        let ev = self.emit_expr(out, end, pad);
        let lo = self.fresh("clo");
        let hi = self.fresh("chi");
        let w = self.fresh("cw");
        let wend = self.fresh("cwe");
        let iv = self.fresh("ci");
        let uf = self.fresh("cuf");
        let wf = self.fresh("cwf");
        let wcode = self.fresh("cwcd");
        let wmsg = self.fresh("cwmg");
        let wline = self.fresh("cwln");
        let wave_sz = if cap == 0 { 4 } else { cap };

        let _ = writeln!(out, "{pad}int64_t {lo} = ({sv}).as.i;");
        let _ = writeln!(out, "{pad}int64_t {hi} = ({ev}).as.i;");
        let _ = writeln!(
            out,
            "{pad}for (int64_t {w} = {lo}; {w} < {hi}; {w} += {wave_sz}) {{"
        );
        let _ = writeln!(
            out,
            "{pad}    int64_t {wend} = ({w} + {wave_sz} < {hi}) ? ({w} + {wave_sz}) : {hi};"
        );
        let _ = writeln!(
            out,
            "{pad}    volatile bool {wf} = false; const char *{wcode} = NULL; char {wmsg}[256] = {{0}}; int {wline} = 0;"
        );
        let _ = writeln!(
            out,
            "{pad}    for (int64_t {iv} = {w}; {iv} < {wend}; ++{iv}) {{"
        );
        let _ = writeln!(out, "{pad}        prpl_unwind_frame_t {uf};");
        let _ = writeln!(out, "{pad}        memset(&{uf}, 0, sizeof({uf}));");
        let _ = writeln!(out, "{pad}        {uf}.prev = g_prpl_unwind;");
        let _ = writeln!(out, "{pad}        g_prpl_unwind = &{uf};");
        let _ = writeln!(out, "{pad}        if (setjmp({uf}.jb) == 0) {{");
        let _ = writeln!(
            out,
            "{pad}            prpl_val_t prpl_v_{var} = pv_int({iv});"
        );
        let _ = writeln!(out, "{pad}            (void)prpl_v_{var};");
        self.push_scope_var(var);
        self.emit_block(out, body, indent + 3, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}        }}");
        let _ = writeln!(out, "{pad}        g_prpl_unwind = {uf}.prev;");
        let _ = writeln!(out, "{pad}        if (g_prpl_in_fault) {{");
        let _ = writeln!(out, "{pad}            if (!{wf}) {{");
        let _ = writeln!(
            out,
            "{pad}                {wf} = true; {wcode} = g_prpl_fault_code; memcpy({wmsg}, g_prpl_fault_msg, sizeof({wmsg})); {wline} = g_prpl_fault_line;"
        );
        let _ = writeln!(out, "{pad}            }}");
        let _ = writeln!(out, "{pad}            g_prpl_in_fault = false;");
        let _ = writeln!(out, "{pad}        }}");
        let _ = writeln!(out, "{pad}    }}");
        let _ = writeln!(out, "{pad}    if ({wf}) {{");
        let _ = writeln!(
            out,
            "{pad}        g_prpl_in_fault = true; g_prpl_fault_code = {wcode}; memcpy(g_prpl_fault_msg, {wmsg}, sizeof(g_prpl_fault_msg)); g_prpl_fault_line = {wline};"
        );
        let _ = writeln!(
            out,
            "{pad}        prpl_rethrow_fault();\n{pad}        break;"
        );
        let _ = writeln!(out, "{pad}    }}");
        let _ = writeln!(out, "{pad}}}");
    }

    fn emit_for_each_list(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        col: &str,
        pat_names: &[String],
        body: &[PirStmt],
        release_temp: bool,
    ) {
        let BlockCtx { pad, indent, in_fn } = ctx;
        let iv = self.fresh("i");
        let lmark = self.fresh("lmark");
        if release_temp {
            let _ = writeln!(
                out,
                "{pad}    prpl_arena_mark_t {lmark} = prpl_arena_save();"
            );
        }
        let _ = writeln!(
            out,
            "{pad}    for (int64_t {iv} = 0; {iv} < {col}.as.list->len; ++{iv}) {{"
        );
        if release_temp {
            let _ = writeln!(out, "{pad}        prpl_arena_rewind({lmark});");
        }
        self.local_vars.push(BTreeSet::new());
        if let Some(first) = pat_names.first() {
            let _ = writeln!(
                out,
                "{pad}        prpl_val_t prpl_v_{first} = {col}.as.list->items[{iv}];"
            );
            let _ = writeln!(out, "{pad}        (void)prpl_v_{first};");
            if let Some(s) = self.local_vars.last_mut() {
                s.insert(first.clone());
            }
        }
        self.emit_block(out, body, indent + 2, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}    }}");
        if release_temp {
            let _ = writeln!(out, "{pad}    prpl_arena_rewind({lmark});");
        }
    }

    fn emit_for_each(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        pat_names: &[String],
        iter: &PirExpr,
        body: &[PirStmt],
    ) {
        let BlockCtx { pad, indent, in_fn } = ctx;
        let it_v = self.emit_expr(out, iter, pad);
        let col = self.fresh("col");
        let release_temp = !body_retains_loop_alloc(self.module, body);
        let _ = writeln!(out, "{pad}prpl_val_t {col} = {it_v};");
        let _ = writeln!(out, "{pad}if ({col}.tag == PV_LIST && {col}.as.list) {{");
        self.emit_for_each_list(out, ctx, &col, pat_names, body, release_temp);
        let _ = writeln!(
            out,
            "{pad}}} else if ({col}.tag == PV_STREAM && {col}.as.stream) {{"
        );
        let sit = self.fresh("sit");
        let snap = self.fresh("msnap");
        let smark = self.fresh("smark");
        let _ = writeln!(out, "{pad}    prpl_val_t {sit};");
        let _ = writeln!(
            out,
            "{pad}    int64_t {snap} = g_prpl_mem ? g_prpl_mem->used : 0;"
        );
        if release_temp {
            let _ = writeln!(
                out,
                "{pad}    prpl_arena_mark_t {smark} = prpl_arena_save();"
            );
            let _ = writeln!(
                out,
                "{pad}    while ((prpl_arena_rewind({smark}), pv_stream_next({col}.as.stream, &{sit}))) {{"
            );
        } else {
            let _ = writeln!(
                out,
                "{pad}    while (pv_stream_next({col}.as.stream, &{sit})) {{"
            );
        }
        self.local_vars.push(BTreeSet::new());
        if let Some(first) = pat_names.first() {
            let _ = writeln!(out, "{pad}        prpl_val_t prpl_v_{first} = {sit};");
            let _ = writeln!(out, "{pad}        (void)prpl_v_{first};");
            if let Some(s) = self.local_vars.last_mut() {
                s.insert(first.clone());
            }
        }
        self.emit_block(out, body, indent + 2, in_fn);
        self.local_vars.pop();
        let _ = writeln!(
            out,
            "{pad}        if (g_prpl_mem && g_prpl_mem->used > {snap}) pv_mem_release(g_prpl_mem->used - {snap});"
        );
        let _ = writeln!(out, "{pad}    }}");
        if release_temp {
            let _ = writeln!(out, "{pad}    prpl_arena_rewind({smark});");
        }
        self.emit_for_each_text(out, &col, pat_names, body, indent, in_fn);
        let _ = writeln!(out, "{pad}}}");
    }

    fn emit_for_each_text(
        &mut self,
        out: &mut String,
        col: &str,
        pat_names: &[String],
        body: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
        let pad = "    ".repeat(indent);
        let release_temp = !body_retains_loop_alloc(self.module, body);
        let _ = writeln!(
            out,
            "{pad}}} else if ({col}.tag == PV_TEXT && {col}.as.s) {{"
        );
        let tp = self.fresh("tp");
        let tmark = self.fresh("tmark");
        let _ = writeln!(
            out,
            "{pad}    const unsigned char *{tp} = (const unsigned char *){col}.as.s;"
        );
        if release_temp {
            let _ = writeln!(
                out,
                "{pad}    prpl_arena_mark_t {tmark} = prpl_arena_save();"
            );
        }
        let _ = writeln!(out, "{pad}    while (*{tp}) {{");
        if release_temp {
            let _ = writeln!(out, "{pad}        prpl_arena_rewind({tmark});");
        }
        let clen = self.fresh("clen");
        let cbuf = self.fresh("cbuf");
        let _ = writeln!(out, "{pad}        size_t {clen} = 1;");
        let _ = writeln!(
            out,
            "{pad}        if ((*{tp} & 0xE0u) == 0xC0u && {tp}[1]) {clen} = 2; else if ((*{tp} & 0xF0u) == 0xE0u && {tp}[1] && {tp}[2]) {clen} = 3; else if ((*{tp} & 0xF8u) == 0xF0u && {tp}[1] && {tp}[2] && {tp}[3]) {clen} = 4;"
        );
        let _ = writeln!(
            out,
            "{pad}        char *{cbuf} = (char *)prpl_rt_alloc({clen} + 1); memcpy({cbuf}, {tp}, {clen}); {cbuf}[{clen}] = '\\0'; {tp} += {clen};"
        );
        self.local_vars.push(BTreeSet::new());
        if let Some(first) = pat_names.first() {
            let _ = writeln!(
                out,
                "{pad}        prpl_val_t prpl_v_{first} = pv_text({cbuf});"
            );
            let _ = writeln!(out, "{pad}        (void)prpl_v_{first};");
            if let Some(s) = self.local_vars.last_mut() {
                s.insert(first.clone());
            }
        }
        self.emit_block(out, body, indent + 2, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}    }}");
        if release_temp {
            let _ = writeln!(out, "{pad}    prpl_arena_rewind({tmark});");
        }
    }

    fn emit_let(&mut self, out: &mut String, pad: &str, name: &str, ty: &Ty, value: &PirExpr) {
        let rv = self.emit_expr(out, value, pad);
        if let Some(pfx) = self.frame_prefix.clone() {
            self.declare_var(name);
            let _ = writeln!(out, "{pad}{pfx}prpl_v_{name} = pv_clone({rv});");
            return;
        }
        let needs_decl = !self.is_declared_in_cur_scope(name);
        self.declare_var(name);
        if needs_decl {
            let _ = writeln!(out, "{pad}prpl_val_t prpl_v_{name} = pv_clone({rv});");
        } else {
            let _ = writeln!(out, "{pad}prpl_v_{name} = pv_clone({rv});");
        }
        // Apply record schema defaults when `let u: User = { ... }`
        if let Ty::Record(rname) = ty
            && let Some(schema) = self.module.records.get(rname)
        {
            let _ = writeln!(
                out,
                "{pad}if (prpl_v_{name}.tag == PV_REC && prpl_v_{name}.as.rec) {{"
            );
            for f in &schema.fields {
                if let Some(ref def_s) = f.default_text {
                    let _ = writeln!(
                        out,
                        "{pad}    if (pv_rec_get_field(prpl_v_{name}, \"{}\").tag == PV_NULL) pv_rec_set_mut(prpl_v_{name}.as.rec, \"{}\", pv_text(\"{}\"));",
                        f.name,
                        f.name,
                        escape_c_str(def_s)
                    );
                } else if let Some(def_i) = f.default_int {
                    let _ = writeln!(
                        out,
                        "{pad}    if (pv_rec_get_field(prpl_v_{name}, \"{}\").tag == PV_NULL) pv_rec_set_mut(prpl_v_{name}.as.rec, \"{}\", pv_int(INT64_C({def_i})));",
                        f.name, f.name
                    );
                }
            }
            let _ = writeln!(out, "{pad}}}");
        }
        let _ = writeln!(out, "{pad}(void)prpl_v_{name};");
    }

    fn emit_bind_pattern(&mut self, out: &mut String, pad: &str, pat: &PirPattern, src_var: &str) {
        match pat {
            PirPattern::Ident(n) if n != "_" => {
                let needs_decl = !self.is_declared_in_cur_scope(n);
                self.declare_var(n);
                if needs_decl {
                    let _ = writeln!(out, "{pad}prpl_val_t prpl_v_{n} = pv_clone({src_var});");
                } else {
                    let _ = writeln!(out, "{pad}prpl_v_{n} = pv_clone({src_var});");
                }
                let _ = writeln!(out, "{pad}(void)prpl_v_{n};");
            }
            PirPattern::Ident(_) => {}
            PirPattern::Record(fields) => self.emit_bind_rec_pattern(out, pad, fields, src_var),
            PirPattern::List(items) => self.emit_bind_list_pattern(out, pad, items, src_var),
        }
    }

    fn emit_bind_rec_pattern(
        &mut self,
        out: &mut String,
        pad: &str,
        fields: &[PirRecPatField],
        src_var: &str,
    ) {
        let mut seen_keys = Vec::new();
        for f in fields {
            match f {
                PirRecPatField::Field { name, pat, default } => {
                    seen_keys.push(name.clone());
                    let fv = self.fresh("rf");
                    let _ = writeln!(
                        out,
                        "{pad}prpl_val_t {fv} = pv_rec_get_field({src_var}, \"{}\");",
                        escape_c_str(name)
                    );
                    let _ = writeln!(out, "{pad}(void){fv};");
                    if let Some(def_e) = default {
                        let _ = writeln!(out, "{pad}if ({fv}.tag == PV_NULL) {{");
                        let dv = self.emit_expr(out, def_e, &format!("{pad}    "));
                        let _ = writeln!(out, "{pad}    {fv} = {dv};");
                        let _ = writeln!(out, "{pad}}}");
                    }
                    self.emit_bind_pattern(out, pad, pat, &fv);
                }
                PirRecPatField::Rest(rname) if rname != "_" => {
                    let n = seen_keys.len();
                    if n > 0 {
                        let sk = self.fresh("skip");
                        let list = seen_keys
                            .iter()
                            .map(|k| format!("\"{}\"", escape_c_str(k)))
                            .collect::<Vec<_>>()
                            .join(", ");
                        let _ = writeln!(out, "{pad}const char *{sk}[{n}] = {{ {list} }};");
                        let rv = self.fresh("rest");
                        let _ = writeln!(
                            out,
                            "{pad}prpl_val_t {rv} = pv_rec_rest({src_var}, {n}, {sk});"
                        );
                        self.emit_bind_pattern(out, pad, &PirPattern::Ident(rname.clone()), &rv);
                    } else {
                        self.emit_bind_pattern(
                            out,
                            pad,
                            &PirPattern::Ident(rname.clone()),
                            src_var,
                        );
                    }
                }
                PirRecPatField::Rest(_) => {}
            }
        }
    }

    fn emit_bind_list_pattern(
        &mut self,
        out: &mut String,
        pad: &str,
        items: &[PirListPatItem],
        src_var: &str,
    ) {
        if let Some(rpos) = items
            .iter()
            .position(|it| matches!(it, PirListPatItem::Rest(_)))
        {
            let suffix_len = items.len() - rpos - 1;
            for (i, item) in items[..rpos].iter().enumerate() {
                self.emit_bind_list_item(out, pad, item, src_var, &format!("{i}"));
            }
            if let PirListPatItem::Rest(rname) = &items[rpos]
                && rname != "_"
            {
                let rv = self.fresh("lrest");
                let _ = writeln!(
                    out,
                    "{pad}prpl_val_t {rv} = pv_list_rest_mid({src_var}, {rpos}, {suffix_len});"
                );
                self.emit_bind_pattern(out, pad, &PirPattern::Ident(rname.clone()), &rv);
            }
            for (j, item) in items[rpos + 1..].iter().enumerate() {
                let off = suffix_len - j;
                let idx_expr = format!(
                    "({src_var}.tag == PV_LIST && {src_var}.as.list ? ({src_var}.as.list->len - {off}) : -1)"
                );
                self.emit_bind_list_item(out, pad, item, src_var, &idx_expr);
            }
        } else {
            for (i, item) in items.iter().enumerate() {
                self.emit_bind_list_item(out, pad, item, src_var, &format!("{i}"));
            }
        }
    }

    fn emit_bind_list_item(
        &mut self,
        out: &mut String,
        pad: &str,
        item: &PirListPatItem,
        src_var: &str,
        idx_c: &str,
    ) {
        if let PirListPatItem::Item { pat, default } = item {
            let iv = self.fresh("li");
            let _ = writeln!(
                out,
                "{pad}prpl_val_t {iv} = pv_list_get_opt({src_var}, {idx_c});"
            );
            let _ = writeln!(out, "{pad}(void){iv};");
            if let Some(def_e) = default {
                let _ = writeln!(out, "{pad}if ({iv}.tag == PV_NULL) {{");
                let dv = self.emit_expr(out, def_e, &format!("{pad}    "));
                let _ = writeln!(out, "{pad}    {iv} = {dv};");
                let _ = writeln!(out, "{pad}}}");
            }
            self.emit_bind_pattern(out, pad, pat, &iv);
        }
    }

    fn emit_assign(
        &mut self,
        out: &mut String,
        pad: &str,
        name: &str,
        op: AssignOp,
        value: &PirExpr,
    ) {
        let rv = self.emit_expr(out, value, pad);
        let lhs = self.var_ref(name);
        match op {
            AssignOp::Set => {
                let _ = writeln!(out, "{pad}{lhs} = pv_clone({rv});");
            }
            AssignOp::Add => {
                let _ = writeln!(out, "{pad}{lhs} = pv_add({lhs}, {rv}, 0);");
            }
            AssignOp::Sub => {
                let _ = writeln!(out, "{pad}{lhs} = pv_sub({lhs}, {rv}, 0);");
            }
            AssignOp::Mul => {
                let _ = writeln!(out, "{pad}{lhs} = pv_mul({lhs}, {rv}, 0);");
            }
            AssignOp::Div => {
                let _ = writeln!(out, "{pad}{lhs} = pv_div({lhs}, {rv}, 0);");
            }
        }
    }

    fn emit_assign_target(
        &mut self,
        out: &mut String,
        pad: &str,
        target: &PirExpr,
        _op: AssignOp,
        value: &PirExpr,
    ) {
        let rv = self.emit_expr(out, value, pad);
        if let PirExpr::Index { base, index, .. } = target
            && let PirExpr::Var(bname, _) = base.as_ref()
        {
            let iv = self.emit_expr(out, index, pad);
            let lhs = self.var_ref(bname);
            let _ = writeln!(out, "{pad}{lhs} = pv_set_index({lhs}, {iv}, {rv}, 0);");
        }
    }

    fn emit_if(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        cond: &PirExpr,
        then_body: &[PirStmt],
        else_body: &[PirStmt],
    ) {
        let BlockCtx { pad, indent, in_fn } = ctx;
        let cv = self.emit_expr(out, cond, pad);
        let _ = writeln!(out, "{pad}if (pv_truthy({cv})) {{");
        self.local_vars.push(BTreeSet::new());
        if let PirExpr::Is {
            expr: inner,
            target: PirIsTarget::Named { bindings, .. },
        } = cond
            && !bindings.is_empty()
        {
            let iv = self.emit_expr(out, inner, &format!("{pad}    "));
            for (bi, bname) in bindings.iter().enumerate() {
                if bname != "_" {
                    self.declare_var(bname);
                    let _ = writeln!(
                        out,
                        "{pad}    prpl_val_t prpl_v_{bname} = ({iv}.tag == PV_ENUM && {iv}.as.en->fields && {bi} < {iv}.as.en->fields->len) ? {iv}.as.en->fields->items[{bi}] : pv_null();"
                    );
                    let _ = writeln!(out, "{pad}    (void)prpl_v_{bname};");
                }
            }
        }
        self.emit_block(out, then_body, indent + 1, in_fn);
        self.local_vars.pop();
        if else_body.is_empty() {
            let _ = writeln!(out, "{pad}}}");
        } else {
            let _ = writeln!(out, "{pad}}} else {{");
            self.local_vars.push(BTreeSet::new());
            self.emit_block(out, else_body, indent + 1, in_fn);
            self.local_vars.pop();
            let _ = writeln!(out, "{pad}}}");
        }
    }
}

#[cfg(test)]
mod cap_parallel_tests {
    use super::*;
    use crate::emit_c11;
    use prpl_check::check_program;
    use prpl_pir::lower_program;
    use prpl_syntax::ast::{BinOp, UnaryOp};
    use prpl_syntax::parse;

    #[test]
    fn test_collect_expr_vars_all_forms() {
        let expr = PirExpr::Call {
            callee: "work".into(),
            args: vec![
                PirExpr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(PirExpr::Var("u".into(), Ty::Int)),
                },
                PirExpr::Spread(Box::new(PirExpr::Var("sp".into(), Ty::Int))),
                PirExpr::Binary {
                    op: BinOp::Add,
                    left: Box::new(PirExpr::Var("l".into(), Ty::Int)),
                    right: Box::new(PirExpr::Var("r".into(), Ty::Int)),
                    ty: Ty::Int,
                },
                PirExpr::Index {
                    base: Box::new(PirExpr::Var("arr".into(), Ty::Int)),
                    index: Box::new(PirExpr::Var("idx".into(), Ty::Int)),
                    ty: Ty::Int,
                },
                PirExpr::MethodCall {
                    receiver: Box::new(PirExpr::Var("obj".into(), Ty::Text)),
                    method: "byte_at".into(),
                    args: vec![PirExpr::Var("argm".into(), Ty::Int)],
                    ret_ty: Ty::Int,
                },
            ],
            ret_ty: Ty::Int,
        };
        let mut vars = BTreeSet::new();
        ValEmitter::collect_expr_vars(&expr, &mut vars);
        for k in ["u", "sp", "l", "r", "arr", "idx", "obj", "argm"] {
            assert!(vars.contains(k), "missing {k}");
        }
    }

    #[test]
    fn test_cap_for_parallel_vs_sequential_modes() {
        let fixed_src = r#"
fn work(x: int, k: int): int { return x + k }
fn text_work(x: int): text { return "ok" }
let k = 10
let par_fixed = for i in 0..4 cap 4 { yield work(i, k) }
let seq_cap1 = for i in 0..4 cap 1 { yield work(i, k) }
let seq_text = for i in 0..4 cap 4 { yield text_work(i) }
print(len(par_fixed) + len(seq_cap1) + len(seq_text))
"#;
        let parsed = parse(fixed_src, "cap_fixed.prpl");
        assert!(parsed.diags.is_empty());
        let checked = check_program(&parsed.program, "cap_fixed.prpl");
        let pir = lower_program(&parsed.program, &checked);
        let c = emit_c11(&pir, None).expect("emit c11");
        assert!(
            c.contains("g_prpl_is_worker_thread = true;"),
            "hoist_cap_parallel_worker must emit worker runner body"
        );
        assert!(c.contains("INT64_C(4)"), "cap 4 must emit fixed cap 4");
        assert!(
            !c.contains("sysconf(_SC_NPROCESSORS_ONLN)"),
            "cap 4 must not use sysconf"
        );
        assert!(c.contains("cap_k"), "captured local k must be hoisted");
        assert_eq!(
            c.matches("_entry, &").count(),
            1,
            "only par_fixed uses pthreads"
        );

        let auto_src = r"
fn work(x: int): int { return x + 1 }
let par_auto = for i in 0..4 cap 0 { yield work(i) }
print(len(par_auto))
";
        let p2 = parse(auto_src, "cap_auto.prpl");
        let c2 = emit_c11(
            &lower_program(&p2.program, &check_program(&p2.program, "cap_auto.prpl")),
            None,
        )
        .expect("emit cap 0");
        assert!(
            c2.contains("sysconf(_SC_NPROCESSORS_ONLN)"),
            "cap 0 must query online processors"
        );
        assert_eq!(c2.matches("_entry, &").count(), 1);
    }
}
