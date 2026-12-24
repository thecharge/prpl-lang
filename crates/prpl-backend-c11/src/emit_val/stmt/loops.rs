//! Emit serial and parallel loops for the C value runtime.

use super::*;

#[derive(Clone, Copy)]
enum StreamMode {
    Owned,
    Scoped,
    Guarded,
}

// Only counters whose iterations install a setjmp frame need to survive a jump.
fn iterator_qualifier(body: &[PirStmt]) -> &'static str {
    use prpl_pir::visit::{Visitor, walk_stmt};
    struct Guard;
    impl Visitor for Guard {
        type Break = ();
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            if matches!(stmt, PirStmt::Defer(_) | PirStmt::CapFor { .. }) {
                return Err(());
            }
            walk_stmt(self, stmt)
        }
    }
    if Guard.block(body).is_err() {
        "volatile "
    } else {
        ""
    }
}

impl ValEmitter<'_> {
    // A jump leaves the current iteration, but enclosing scopes stay live.
    fn emit_iteration(&mut self, out: &mut String, body: &[PirStmt], indent: usize, in_fn: bool) {
        self.emit_guarded_iteration(out, body, indent, in_fn);
        out.push_str("#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n    if (g_prpl_in_fault) break;\n#endif\n");
    }

    fn emit_guarded_iteration(
        &mut self,
        out: &mut String,
        body: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
        let outer = std::mem::replace(&mut self.loop_defer_base, self.active_defers.len());
        self.emit_block(out, body, indent, in_fn);
        self.loop_defer_base = outer;
    }

    pub(super) fn emit_loop_stmt(
        &mut self,
        out: &mut String,
        stmt: &PirStmt,
        indent: usize,
        in_fn: bool,
    ) {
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
                inclusive,
                body,
            } => self.emit_for_range(out, bctx, var, (start, end, *inclusive), body),
            PirStmt::CapFor {
                var,
                start,
                end,
                inclusive,
                cap,
                body,
            } => self.emit_cap_for(out, bctx, var, (start, end, *inclusive), *cap, body),
            PirStmt::ForRecordList {
                var,
                list_var,
                body,
                ..
            } => {
                let lv = self.var_ref(list_var);
                let iv = self.fresh("i");
                let qualifier = iterator_qualifier(body);
                let _ = writeln!(
                    out,
                    "{pad}if (({lv}).tag == PV_LIST && ({lv}).as.list) for ({qualifier}int64_t {iv} = 0; {iv} < ({lv}).as.list->len; ++{iv}) {{"
                );
                let _ = writeln!(
                    out,
                    "{pad}    prpl_val_t prpl_v_{var} = pv_at(({lv}).as.list, {iv});"
                );
                self.push_scope_var(var);
                self.emit_iteration(out, body, indent + 1, in_fn);
                self.local_vars.pop();
                let _ = writeln!(out, "{pad}}}");
            }
            PirStmt::ForEach {
                pat_names,
                iter,
                body,
                cap,
            } => self.emit_for_each(out, bctx, pat_names, iter, body, *cap),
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
        let rewind = self.loop_mark(out, pad, cond, body);
        let _ = writeln!(out, "{pad}for (;;) {{");
        let cpad = format!("{pad}    ");
        if let Some(mark) = &rewind {
            mark.emit(out, &cpad);
        }
        if let Some(c) = cond {
            let cv = self.emit_expr(out, c, &cpad);
            let _ = writeln!(out, "{cpad}if (!pv_truthy({cv})) break;");
        }
        self.local_vars.push(BTreeSet::new());
        self.emit_iteration(out, body, indent + 1, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}}}");
        if let Some(mark) = rewind {
            mark.emit(out, pad);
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
        (start, end, inclusive): (&PirExpr, &PirExpr, bool),
        body: &[PirStmt],
    ) {
        let BlockCtx { pad, indent, in_fn } = ctx;
        let sv = self.emit_expr(out, start, pad);
        let lo = self.fresh("start");
        let _ = writeln!(out, "{pad}int64_t {lo} = ({sv}).as.i;");
        let ev = self.emit_expr(out, end, pad);
        let hi = self.fresh("end");
        let iv = self.fresh("idx");
        let qualifier = iterator_qualifier(body);
        let _ = writeln!(out, "{pad}int64_t {hi} = ({ev}).as.i;");
        let guard = (!inclusive && matches!(start, PirExpr::Int(0)))
            .then(|| self.packed_reduction(var, body, &hi))
            .flatten();
        if let Some(test) = &guard {
            let _ = writeln!(out, "{pad}if (!{test}) {{");
        }
        let rewind = self.loop_mark(out, pad, None, body);
        let head = crate::range::header(&iv, &lo, &hi, inclusive, qualifier);
        let _ = writeln!(out, "{pad}{head}");
        if let Some(mark) = &rewind {
            mark.emit(out, &format!("{pad}    "));
        }
        let _ = writeln!(out, "{pad}    prpl_val_t prpl_v_{var} = pv_int({iv});");
        let _ = writeln!(out, "{pad}    (void)prpl_v_{var};");
        self.push_scope_var(var);
        self.emit_iteration(out, body, indent + 1, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}}}");
        if let Some(mark) = rewind {
            mark.emit(out, pad);
        }
        if guard.is_some() {
            let _ = writeln!(out, "{pad}}}");
        }
    }

    fn emit_cap_for(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        var: &str,
        (start, end, inclusive): (&PirExpr, &PirExpr, bool),
        cap: usize,
        body: &[PirStmt],
    ) {
        if cap != 1
            && let Some(target_var) = self.yield_target.clone()
            && let [PirStmt::Yield(yield_expr)] = body
            && self.is_parallel_safe_yield(yield_expr)
        {
            self.emit_cap_for_parallel(
                out,
                ctx,
                var,
                (start, end, inclusive),
                cap,
                yield_expr,
                &target_var,
                None,
            );
            return;
        }
        if cap != 1 {
            out.push_str("#pragma message(PRPL_MSG_CAP_ORDERED)\n");
        }
        self.emit_cap_for_sequential(out, ctx, var, (start, end, inclusive), cap, body);
    }

    fn is_parallel_safe_yield(&self, expr: &PirExpr) -> bool {
        self.scalar_yield(expr)
            || self.read_kernel(expr)
            || matches!(expr, PirExpr::Call {callee, args, ..} if self.scalar_kernel(callee, args))
    }

    fn collect_expr_vars(expr: &PirExpr, out: &mut BTreeSet<String>) {
        match expr {
            PirExpr::Var(n, _) | PirExpr::Field { base: n, .. } | PirExpr::ListLen(n) => {
                out.insert(n.clone());
            }
            PirExpr::FieldExpr { base: inner, .. }
            | PirExpr::Unary { expr: inner, .. }
            | PirExpr::Spread(inner) => {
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
        let _ = writeln!(h, "    int64_t lo;\n    uint64_t count;");
        let _ = writeln!(
            h,
            "    prpl_vlist_t *rows;\n    prpl_val_t *slots;\n    prpl_owner *outputs;\n    unsigned depth;"
        );
        for c in captures {
            let _ = writeln!(h, "    prpl_val_t cap_{c};");
        }
        let _ = writeln!(
            h,
            "    _Atomic int faulted;\n    const char *fault_code;\n    char fault_msg[256];\n    int fault_line;\n}} {wid}_ctx_t;"
        );
        let _ = writeln!(h, "static void {wid}_run({wid}_ctx_t *_ctx) {{");
        if self.read_kernel(yield_expr) {
            h.push_str("    unsigned saved_depth = prpl_depth, saved_read = prpl_read_depth;\n    prpl_read_depth = prpl_depth = _ctx->depth + 1;\n");
        }
        for c in captures {
            let _ = writeln!(
                h,
                "    prpl_val_t prpl_v_{c} = _ctx->cap_{c}; (void)prpl_v_{c};"
            );
        }
        let _ = writeln!(
            h,
            "    for (volatile uint64_t _slot = prpl_lane; _slot < _ctx->count; _slot += prpl_stride) {{\n        int64_t _wi = _ctx->lo + (int64_t)_slot;\n        if (atomic_load_explicit(&_ctx->faulted, memory_order_relaxed)) break;\n        PRPL_OBSERVE_CAP(start, _wi, prpl_stride, prpl_lane);\n        prpl_unwind_frame_t _wuf;\n        memset(&_wuf, 0, sizeof(_wuf));\n        _wuf.prev = g_prpl_unwind;\n        prpl_enter_frame(&_wuf);\n        if (setjmp(_wuf.jb) == 0) {{\n            prpl_val_t prpl_v_{var} = _ctx->rows ? pv_at(_ctx->rows, _wi) : pv_int(_wi); (void)prpl_v_{var};"
        );
        let saved_locals = std::mem::take(&mut self.local_vars);
        let saved_muts = std::mem::take(&mut self.mut_ref_vars);
        let mut wlocals: BTreeSet<String> = captures.iter().cloned().collect();
        wlocals.insert(var.to_owned());
        self.local_vars = vec![wlocals];
        let ye_c = self.emit_expr(&mut h, yield_expr, "            ");
        let aggregate = self.read_kernel(yield_expr);
        let ye_c = if aggregate {
            format!("prpl_cap_copy(&_ctx->outputs[_slot], {ye_c})")
        } else {
            ye_c
        };
        let restore = if aggregate {
            "    prpl_depth = saved_depth; prpl_read_depth = saved_read;\n"
        } else {
            ""
        };
        self.local_vars = saved_locals;
        self.mut_ref_vars = saved_muts;
        let _ = writeln!(
            h,
            "            _ctx->slots[_slot] = {ye_c};\n            PRPL_OBSERVE_CAP(finish, _wi, prpl_stride, prpl_lane);\n        }}\n        g_prpl_unwind = _wuf.prev;\n        if (g_prpl_in_fault) {{\n            PRPL_OBSERVE_CAP(fault, _wi, prpl_stride, prpl_lane);\n            if (atomic_exchange(&_ctx->faulted, 1) == 0) {{\n                _ctx->fault_code = g_prpl_fault_code;\n                memcpy(_ctx->fault_msg, g_prpl_fault_msg, sizeof(_ctx->fault_msg));\n                _ctx->fault_line = g_prpl_fault_line;\n            }}\n            g_prpl_in_fault = false;\n            break;\n        }}\n    }}\n{restore}}}\nstatic void *{wid}_entry(void *_arg) {{ {wid}_run(({wid}_ctx_t *)_arg); return NULL; }}\n#endif\n"
        );
        self.hoisted_lambdas.push_str(&h);
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_cap_for_parallel(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        var: &str,
        (start, end, inclusive): (&PirExpr, &PirExpr, bool),
        cap: usize,
        yield_expr: &PirExpr,
        target_var: &str,
        rows: Option<&str>,
    ) {
        self.cap_width = self.cap_width.max(cap);
        self.auto_cap |= cap == 0;
        let BlockCtx { pad, indent, in_fn } = ctx;
        let _ = writeln!(
            out,
            "#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)"
        );
        let sv = self.emit_expr(out, start, pad);
        let lo = self.fresh("clo");
        let _ = writeln!(out, "{pad}int64_t {lo} = ({sv}).as.i;");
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

        let row_ptr = rows.map_or_else(|| "NULL".to_owned(), |col| format!("{col}.as.list"));
        let upper = if rows.is_some() {
            format!("{row_ptr}->len")
        } else {
            let ev = self.emit_expr(out, end, pad);
            format!("({ev}).as.i")
        };
        let extra = if inclusive {
            format!(
                "if ({hi} >= {lo}) {{ if ({cnt}_size == UINT64_MAX) prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, g_prpl_allocation_line); ++{cnt}_size; }}"
            )
        } else {
            String::new()
        };
        let max_t = if cap == 0 {
            "((int64_t)sysconf(_SC_NPROCESSORS_ONLN) > 0 ? (int64_t)sysconf(_SC_NPROCESSORS_ONLN) : 4)".to_owned()
        } else {
            format!("INT64_C({cap})")
        };
        let _ = writeln!(
            out,
            "{pad}int64_t {hi} = {upper};\n{pad}uint64_t {cnt}_size = ({hi} > {lo}) ? (uint64_t){hi} - (uint64_t){lo} : 0;\n{pad}{extra}\n{pad}if ({cnt}_size > SIZE_MAX / sizeof(prpl_val_t)) prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, g_prpl_allocation_line);\n{pad}int64_t {cnt} = (int64_t){cnt}_size;\n{pad}if ({cnt} > 0) {{\n{pad}    {wid}_ctx_t {wid}_c;\n{pad}    memset(&{wid}_c, 0, sizeof({wid}_c));\n{pad}    {wid}_c.lo = {lo};\n{pad}    {wid}_c.count = {cnt}_size;\n{pad}    {wid}_c.rows = {row_ptr};\n{pad}    atomic_init(&{wid}_c.faulted, 0);\n{pad}    {wid}_c.slots = prpl_rt_alloc((size_t){cnt} * sizeof(prpl_val_t));\n{pad}    if (!{wid}_c.slots) prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);"
        );
        let collect = if self.read_kernel(yield_expr) {
            let _ = writeln!(
                out,
                "{pad}    {wid}_c.outputs = prpl_cap_outputs({cnt}_size); {wid}_c.depth = prpl_depth;"
            );
            format!("{pad}    prpl_cap_collect({wid}_c.outputs, {cnt}_size);\n")
        } else {
            String::new()
        };
        for c in &captures {
            let vr = self.var_ref(c);
            let _ = writeln!(out, "{pad}    {wid}_c.cap_{c} = pv_share({vr});");
        }
        let _ = writeln!(
            out,
            "{pad}    int64_t {wid}_nt = {max_t};\n{pad}    if ({wid}_nt > {cnt}) {wid}_nt = {cnt};\n{pad}    if ({wid}_nt > 64) {wid}_nt = 64;\n{pad}    if ({wid}_nt < 1) {wid}_nt = 1;\n{pad}    prpl_cap_job {wid}_job = {{0}};\n{pad}    size_t {wid}_lane = prpl_lane, {wid}_stride = prpl_stride;\n{pad}    prpl_cap_submit(&{wid}_job, {wid}_entry, &{wid}_c, (size_t){wid}_nt);\n{pad}    prpl_lane = 0; prpl_stride = {wid}_job.width;\n{pad}    {wid}_run(&{wid}_c);\n{pad}    prpl_lane = {wid}_lane; prpl_stride = {wid}_stride;\n{pad}    prpl_cap_finish(&{wid}_job);\n{collect}{pad}    if (atomic_load(&{wid}_c.faulted)) {{\n{pad}        g_prpl_in_fault = true; g_prpl_fault_code = {wid}_c.fault_code; memcpy(g_prpl_fault_msg, {wid}_c.fault_msg, sizeof(g_prpl_fault_msg)); g_prpl_fault_line = {wid}_c.fault_line;\n{pad}        prpl_rethrow_fault();\n{pad}    }} else {{\n{pad}        for (int64_t _ri = 0; _ri < {cnt}; ++_ri) pv_list_push_mut({target_var}.as.list, {wid}_c.slots[_ri]);\n{pad}    }}\n{pad}}}\n#else"
        );
        out.push_str("#pragma message(PRPL_MSG_CAP_TARGET)\n");
        let fallback_body = [PirStmt::Yield(yield_expr.clone())];
        if let Some(col) = rows {
            self.emit_for_each_list(out, ctx, col, &[var.to_owned()], &fallback_body, false);
            let _ = writeln!(out, "#endif");
            return;
        }
        self.emit_cap_for_sequential(
            out,
            BlockCtx { pad, indent, in_fn },
            var,
            (start, end, inclusive),
            cap,
            &fallback_body,
        );
        let _ = writeln!(out, "#endif");
    }

    fn emit_wave_head(
        &mut self,
        out: &mut String,
        pad: &str,
        (start, end, inclusive): (&PirExpr, &PirExpr, bool),
        cap: usize,
        w: &str,
        wend: &str,
    ) -> String {
        let sv = self.emit_expr(out, start, pad);
        let lo = self.fresh("clo");
        let hi = self.fresh("chi");
        let _ = writeln!(out, "{pad}volatile int64_t {lo} = ({sv}).as.i;");
        let ev = self.emit_expr(out, end, pad);
        // The sequential fallback has one worker. Fixed caps still define
        // the fault boundary for a wave, as they do on the Tier-0 VM.
        let wave_sz = cap.max(1);

        let _ = writeln!(out, "{pad}volatile int64_t {hi} = ({ev}).as.i;");
        let cmp = if inclusive { "<=" } else { "<" };
        let last = if inclusive {
            hi.clone()
        } else {
            format!("({hi} - 1)")
        };
        let _ = writeln!(
            out,
            "{pad}for (volatile int64_t {w} = {lo}; {w} {cmp} {hi};) {{"
        );
        let _ = writeln!(
            out,
            "{pad}    volatile int64_t {wend} = ((uint64_t){last} - (uint64_t){w} >= UINT64_C({wave_sz})) ? {w} + INT64_C({wave_sz}) - 1 : {last};"
        );
        last
    }

    fn emit_cap_for_sequential(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        var: &str,
        bounds: (&PirExpr, &PirExpr, bool),
        cap: usize,
        body: &[PirStmt],
    ) {
        let BlockCtx { pad, indent, in_fn } = ctx;
        let w = self.fresh("cw");
        let wend = self.fresh("cwe");
        let last = self.emit_wave_head(out, pad, bounds, cap, &w, &wend);
        let offset = self.fresh("coff");
        let iv = self.fresh("ci");
        let uf = self.fresh("cuf");
        let wf = self.fresh("cwf");
        let wcode = self.fresh("cwcd");
        let wmsg = self.fresh("cwmg");
        let wline = self.fresh("cwln");
        let _ = writeln!(
            out,
            "{pad}    volatile bool {wf} = false; const char *volatile {wcode} = NULL; char {wmsg}[256] = {{0}}; volatile int {wline} = 0;"
        );
        let _ = writeln!(
            out,
            "{pad}    volatile int64_t {offset} = 0;\n{pad}    for (; {offset} <= {wend} - {w}; ++{offset}) {{\n{pad}        const int64_t {iv} = {w} + {offset};"
        );
        let _ = writeln!(out, "{pad}        PRPL_OBSERVE_CAP(start, {iv}, 1, 0);");
        let _ = writeln!(out, "{pad}        prpl_unwind_frame_t {uf};");
        let _ = writeln!(out, "{pad}        memset(&{uf}, 0, sizeof({uf}));");
        let _ = writeln!(out, "{pad}        {uf}.prev = g_prpl_unwind;");
        let _ = writeln!(out, "{pad}        prpl_enter_frame(&{uf});");
        let _ = writeln!(out, "{pad}        if (setjmp({uf}.jb) == 0) {{");
        let _ = writeln!(
            out,
            "{pad}            prpl_val_t prpl_v_{var} = pv_int({iv});"
        );
        let _ = writeln!(out, "{pad}            (void)prpl_v_{var};");
        self.push_scope_var(var);
        // A skip, stop or return must unlink the wave's setjmp frame. Keep
        // it below block defers so that cleanup faults reach the wave guard.
        let outer = std::mem::replace(&mut self.loop_defer_base, self.active_defers.len());
        self.active_defers.push((uf.clone(), Cleanup::Unlink));
        self.emit_block(out, body, indent + 3, in_fn);
        self.active_defers.pop();
        self.loop_defer_base = outer;
        self.local_vars.pop();
        let _ = writeln!(
            out,
            "{pad}            PRPL_OBSERVE_CAP(finish, {iv}, 1, 0);"
        );
        let _ = writeln!(out, "{pad}        }}");
        let _ = writeln!(out, "{pad}        g_prpl_unwind = {uf}.prev;");
        let _ = writeln!(out, "{pad}        if (g_prpl_in_fault) {{");
        let _ = writeln!(out, "{pad}            PRPL_OBSERVE_CAP(fault, {iv}, 1, 0);");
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
        // A stop exits the entire ordered loop, even in the middle of a wave.
        let _ = writeln!(
            out,
            "{pad}    if ({offset} <= {wend} - {w} || {wend} == {last}) break;"
        );
        let _ = writeln!(out, "{pad}    {w} = {wend} + 1;");
        let _ = writeln!(out, "{pad}}}");
    }

    // A positive mark skips the element before boxing. Every other case keeps
    // normal indexing, including negative offsets, type faults and bounds checks.
    fn marked_guard(&self, binding: &str, body: &[PirStmt]) -> Option<String> {
        let PirStmt::If {
            cond: PirExpr::Index { base, index, .. },
            then_body,
            else_body,
        } = body.first()?
        else {
            return None;
        };
        let (PirExpr::Var(flags, _), PirExpr::Var(key, _)) = (base.as_ref(), index.as_ref()) else {
            return None;
        };
        if flags == binding
            || key != binding
            || !matches!(then_body.as_slice(), [PirStmt::Skip])
            || !else_body.is_empty()
            || body.iter().any(|stmt| matches!(stmt, PirStmt::Defer(_)))
        {
            return None;
        }
        Some(self.var_ref(flags))
    }

    fn emit_mark_guard(
        &self,
        out: &mut String,
        pad: &str,
        binding: &str,
        body: &[PirStmt],
    ) -> usize {
        if self.file_mark.is_some() {
            return 0;
        }
        let Some(flags) = self.marked_guard(binding, body) else {
            return 0;
        };
        let Some(PirStmt::AssignTarget {
            target: PirExpr::Index { base, index, .. },
            op: AssignOp::Set,
            value: PirExpr::Bool(true),
            guard: None,
            contract: None,
            ..
        }) = body.get(1)
        else {
            return 0;
        };
        let (PirExpr::Var(name, _), PirExpr::Var(key, _)) = (base.as_ref(), index.as_ref()) else {
            return 0;
        };
        if key != binding
            || self.var_ref(name) != flags
            || self.cleanup_vars.contains(name)
            || self.mut_ref_vars.contains(name)
        {
            return 0;
        }
        let _ = writeln!(
            out,
            "{pad}        if (pv_test_and_mark(&{flags}, prpl_v_{binding})) continue;"
        );
        2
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
        let qualifier = iterator_qualifier(body);
        let rewind = if release_temp {
            self.loop_mark(out, &format!("{pad}    "), None, body)
        } else {
            None
        };
        let _ = writeln!(
            out,
            "{pad}    for ({qualifier}int64_t {iv} = 0; {iv} < {col}.as.list->len; ++{iv}) {{"
        );
        if let Some(mark) = &rewind {
            mark.emit(out, &format!("{pad}        "));
        }
        self.local_vars.push(BTreeSet::new());
        let mut consumed = 0;
        if let Some(first) = pat_names.first() {
            let _ = writeln!(
                out,
                "{pad}        prpl_val_t prpl_v_{first} = pv_at({col}.as.list, {iv});"
            );
            let _ = writeln!(out, "{pad}        (void)prpl_v_{first};");
            consumed = self.emit_mark_guard(out, pad, first, body);
            if let Some(s) = self.local_vars.last_mut() {
                s.insert(first.clone());
            }
        }
        self.emit_iteration(out, &body[consumed..], indent + 2, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}    }}");
        if let Some(mark) = rewind {
            mark.emit(out, &format!("{pad}    "));
        }
    }

    fn emit_for_each(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        pat_names: &[String],
        iter: &PirExpr,
        body: &[PirStmt],
        cap: Option<usize>,
    ) {
        let BlockCtx { pad, indent, in_fn } = ctx;
        let it_v = self.emit_expr(out, iter, pad);
        let col = self.fresh("col");
        let release_temp = !body_retains_loop_alloc(self.module, body);
        let _ = writeln!(out, "{pad}prpl_val_t {col} = {it_v};");
        let _ = writeln!(out, "{pad}if ({col}.tag == PV_LIST && {col}.as.list) {{");
        if let Some(width) = cap
            && width != 1
            && let [var] = pat_names
            && let [PirStmt::Yield(expr)] = body
            && let Some(target) = self.yield_target.clone()
            && self.is_parallel_safe_yield(expr)
        {
            self.emit_cap_for_parallel(
                out,
                ctx,
                var,
                (&PirExpr::Int(0), &PirExpr::Int(0), false),
                width,
                expr,
                &target,
                Some(&col),
            );
        } else {
            if cap.is_some_and(|width| width != 1) {
                out.push_str("#pragma message(PRPL_MSG_CAP_ORDERED)\n");
            }
            self.emit_for_each_list(out, ctx, &col, pat_names, body, true);
        }
        let _ = writeln!(
            out,
            "{pad}}} else if ({col}.tag == PV_STREAM && {col}.as.stream) {{"
        );
        let guarded = !release_temp
            && self.file_mark.is_none()
            && cap.is_none()
            && super::super::helpers::guarded_file_loop(self.module, iter, body);
        let mode = if guarded {
            StreamMode::Guarded
        } else if release_temp {
            StreamMode::Scoped
        } else {
            StreamMode::Owned
        };
        self.emit_stream(out, ctx, &col, (pat_names, iter), body, mode);
        self.emit_for_each_text(out, &col, pat_names, body, indent, in_fn);
        let _ = writeln!(out, "{pad}}}");
    }

    fn emit_stream(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        col: &str,
        binding: (&[String], &PirExpr),
        body: &[PirStmt],
        mode: StreamMode,
    ) {
        let BlockCtx { pad, indent, in_fn } = ctx;
        let (pat_names, iter) = binding;
        let guarded = matches!(mode, StreamMode::Guarded);
        let release_temp = !matches!(mode, StreamMode::Owned);
        let sit = self.fresh("sit");
        let smark = self.fresh("smark");
        let _ = writeln!(out, "{pad}    {col} = pv_stream_open({col});");
        let guard = self.fresh("stream_guard");
        let _ = writeln!(
            out,
            "{pad}    prpl_unwind_frame_t {guard} = {{.prev = g_prpl_unwind}};"
        );
        let _ = writeln!(out, "{pad}    prpl_enter_frame(&{guard});");
        let _ = writeln!(out, "{pad}    if (setjmp({guard}.jb) == 0) {{");
        self.active_defers
            .push((guard, Cleanup::Stream(col.to_owned())));
        let _ = writeln!(out, "{pad}    prpl_val_t {sit};");
        if release_temp {
            let _ = writeln!(
                out,
                "{pad}    prpl_arena_mark_t {smark} = prpl_arena_save();"
            );
            let _ = writeln!(
                out,
                "{pad}    while (pv_stream_next_scoped({col}.as.stream, &{sit}, &{smark})) {{"
            );
        } else {
            let _ = writeln!(
                out,
                "{pad}    while ({}({col}.as.stream, &{sit})) {{",
                if window::borrows_window(iter, pat_names, body) {
                    "pv_next_window"
                } else {
                    "pv_stream_next"
                }
            );
        }
        self.bind_stream_item(out, pad, pat_names, &sit);
        if guarded {
            self.file_mark = Some(smark.clone());
        }
        self.emit_iteration(out, body, indent + 2, in_fn);
        if guarded {
            self.file_mark = None;
        }
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}    }}");
        if release_temp {
            let _ = writeln!(out, "{pad}    prpl_arena_rewind({smark});");
        }
        let _ = writeln!(out, "{pad}    }}");
        let (guard, cleanup) = self.active_defers.pop().expect("registered stream");
        self.emit_cleanup(out, pad, &guard, &cleanup);
        let _ = writeln!(out, "{pad}    if (g_prpl_in_fault) prpl_rethrow_fault();");
    }

    fn bind_stream_item(&mut self, out: &mut String, pad: &str, pat_names: &[String], sit: &str) {
        self.local_vars.push(BTreeSet::new());
        if let Some(first) = pat_names.first() {
            let _ = writeln!(out, "{pad}        prpl_val_t prpl_v_{first} = {sit};");
            let _ = writeln!(out, "{pad}        (void)prpl_v_{first};");
            if let Some(s) = self.local_vars.last_mut() {
                s.insert(first.clone());
            }
        }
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
        let _ = writeln!(
            out,
            "{pad}}} else if ({col}.tag == PV_TEXT && {col}.as.s) {{"
        );
        let tp = self.fresh("tp");
        let qualifier = iterator_qualifier(body);
        let rewind = self.loop_mark(out, &format!("{pad}    "), None, body);
        let _ = writeln!(
            out,
            "{pad}    const unsigned char *{qualifier}{tp} = (const unsigned char *){col}.as.s;"
        );
        let end = self.fresh("text_end");
        let _ = writeln!(
            out,
            "{pad}    const unsigned char *{end} = {tp} + pv_text_bytes({col});"
        );
        let _ = writeln!(out, "{pad}    while ({tp} < {end}) {{");
        if let Some(mark) = &rewind {
            mark.emit(out, &format!("{pad}        "));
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
            "{pad}        char *{cbuf} = (char *)prpl_rt_alloc(5); if ({cbuf}) memcpy({cbuf}, {tp}, {clen}); {tp} += {clen};"
        );
        self.local_vars.push(BTreeSet::new());
        if let Some(first) = pat_names.first() {
            let _ = writeln!(
                out,
                "{pad}        prpl_val_t prpl_v_{first} = pv_text_n({cbuf}, {clen});"
            );
            let _ = writeln!(out, "{pad}        (void)prpl_v_{first};");
            if let Some(s) = self.local_vars.last_mut() {
                s.insert(first.clone());
            }
        }
        self.emit_iteration(out, body, indent + 2, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}    }}");
        if let Some(mark) = rewind {
            mark.emit(out, &format!("{pad}    "));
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
    fn sequential_waves_follow_the_vm_for_auto_and_fixed_caps() {
        for (cap, width) in [("auto", 1), ("1", 1), ("3", 3)] {
            let source = format!("let out = for i in 0..7 cap {cap} {{ yield i }}\nprint(out)");
            let parsed = parse(&source, "wave.prpl");
            assert!(parsed.diags.is_empty());
            let checked = check_program(&parsed.program, "wave.prpl");
            let c = emit_c11(&lower_program(&parsed.program, &checked), None).unwrap();
            assert!(c.contains(&format!(">= UINT64_C({width})) ?")), "{cap}");
            assert!(c.contains(&format!("+ INT64_C({width}) - 1 :")), "{cap}");
        }
    }

    #[test]
    fn test_collect_expr_vars_all_forms() {
        let expr = PirExpr::Call {
            callee: "work".into(),
            line: 1,
            args: vec![
                PirExpr::Unary {
                    line: 1,
                    op: UnaryOp::Neg,
                    expr: Box::new(PirExpr::Var("u".into(), Ty::Int)),
                },
                PirExpr::Spread(Box::new(PirExpr::Var("sp".into(), Ty::Int))),
                PirExpr::Binary {
                    op: BinOp::Add,
                    left: Box::new(PirExpr::Var("l".into(), Ty::Int)),
                    right: Box::new(PirExpr::Var("r".into(), Ty::Int)),
                    ty: Ty::Int,
                    line: 1,
                },
                PirExpr::Index {
                    line: 1,
                    base: Box::new(PirExpr::Var("arr".into(), Ty::Int)),
                    index: Box::new(PirExpr::Var("idx".into(), Ty::Int)),
                    ty: Ty::Int,
                },
                PirExpr::MethodCall {
                    line: 1,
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
        let fixed_src = r"
fn work(x: int, k: int): int { return x + k }
fn text_work(x: int): text { return `ok` }
let k = 10
let par_fixed = for i in 0..4 cap 4 { yield work(i, k) }
let seq_cap1 = for i in 0..4 cap 1 { yield work(i, k) }
let seq_text = for i in 0..4 cap 4 { yield text_work(i) }
print(len(par_fixed) + len(seq_cap1) + len(seq_text))
";
        let parsed = parse(fixed_src, "cap_fixed.prpl");
        assert!(parsed.diags.is_empty());
        let checked = check_program(&parsed.program, "cap_fixed.prpl");
        let pir = lower_program(&parsed.program, &checked);
        let c = emit_c11(&pir, None).expect("emit c11");
        assert!(
            c.contains("g_prpl_is_worker_thread = true;")
                && c.contains("PRPL_OBSERVE_CAP(start, _wi, prpl_stride, prpl_lane)")
                && !c.contains("_cleanup_tls"),
            "only actual pool threads own worker cleanup, including during nested dispatch"
        );
        assert!(c.contains("INT64_C(4)"), "cap 4 must emit fixed cap 4");
        assert!(
            !c.contains("(int64_t)sysconf(_SC_NPROCESSORS_ONLN) > 0"),
            "cap 4 must not use cap-0 dynamic sysconf width"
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
            c2.contains("(int64_t)sysconf(_SC_NPROCESSORS_ONLN) > 0"),
            "cap 0 must query online processors"
        );
        assert_eq!(c2.matches("_entry, &").count(), 1);
    }
}
