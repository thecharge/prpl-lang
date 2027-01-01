//! Stackless C11 generator coroutine emitter (`Task 6.7`):
//! lowers `: yield T` generator functions into `prpl_frame_<name>` structs with
//! `prpl_task_hdr_t`, `switch (f->hdr.state)`, resumable `while` / `for i in lo..hi` loops,
//! and MSB→LSB `defer_mask` unwinding on completion or fault.

use crate::emit_val::ValEmitter;
use prpl_pir::{PirExpr, PirFn, PirStmt};
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// Emit a complete stackless coroutine frame, MSB→LSB `defer_mask` unwinder,
/// resumable `prpl_step_<name>(void *raw, prpl_val_t *yield_out)` state machine,
/// and `prpl_fn_<name>` constructor returning a lazy `PV_STREAM`.
pub(crate) fn emit_generator_fn(em: &mut ValEmitter<'_>, out: &mut String, func: &PirFn) {
    let fname = &func.name;
    let mut locals = BTreeSet::new();
    let mut defers = Vec::new();
    let mut cursors = 0;
    let mut ranges = 0;
    collect_gen_vars(
        &func.body,
        &mut locals,
        &mut defers,
        &mut cursors,
        &mut ranges,
    );
    for (p, _) in &func.params {
        locals.remove(p);
    }

    emit_frame_struct(out, func, &locals, cursors, ranges);

    let saved_frame = em.frame_prefix.take();
    em.frame_prefix = Some("f->".to_owned());
    let saved_locals = std::mem::take(&mut em.local_vars);
    let mut all_vars: BTreeSet<String> = func.params.iter().map(|(n, _)| n.clone()).collect();
    all_vars.extend(locals.iter().cloned());
    let _ = writeln!(out, "static void prpl_promote_{fname}(void *raw) {{");
    let _ = writeln!(out, "    prpl_frame_{fname} *f = raw; (void)f;");
    for index in 0..cursors {
        let _ = writeln!(
            out,
            "    f->cursor[{index}].input = prpl_promote(f->cursor[{index}].input);"
        );
    }
    for name in &all_vars {
        let _ = writeln!(
            out,
            "    f->prpl_v_{name} = prpl_promote(f->prpl_v_{name});"
        );
    }
    out.push_str("}\n");
    em.local_vars = vec![all_vars];

    emit_unwinder(em, out, fname, &defers, cursors);
    emit_step_fn(em, out, func, !defers.is_empty() || cursors != 0);

    em.frame_prefix = saved_frame;
    em.local_vars = saved_locals;

    emit_ctor_fn(out, func, em.package_index(fname));
}

fn emit_frame_struct(
    out: &mut String,
    func: &PirFn,
    locals: &BTreeSet<String>,
    cursors: usize,
    ranges: usize,
) {
    let fname = &func.name;
    let _ = writeln!(out, "typedef struct prpl_frame_{fname} {{");
    out.push_str("    prpl_task_hdr_t hdr;\n");
    if func.param_defaults.iter().any(Option::is_some) {
        out.push_str("    int argc;\n");
    }
    for (p, _) in &func.params {
        let _ = writeln!(out, "    prpl_val_t prpl_v_{p};");
    }
    for l in locals {
        let _ = writeln!(out, "    prpl_val_t prpl_v_{l};");
    }
    if cursors > 0 {
        let _ = writeln!(out, "    prpl_generator_cursor cursor[{cursors}];");
    }
    if ranges > 0 {
        let _ = writeln!(out, "    int64_t _loop_cur[{ranges}];");
        let _ = writeln!(out, "    int64_t _loop_end[{ranges}];");
    }
    let _ = writeln!(out, "}} prpl_frame_{fname};\n");
}

// Yield suspends a scope. Only an exit, including a consumer's early close,
// runs the actions registered in that scope. A child cursor participates in
// the same ordering as defer, between the loop body and its enclosing block.
enum Cleanup<'a> {
    Defer(&'a PirExpr),
    Cursor(usize),
}

fn emit_unwinder(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    fname: &str,
    actions: &[Cleanup<'_>],
    cursors: usize,
) {
    let _ = writeln!(
        out,
        "static void prpl_unwind_to_{fname}(prpl_frame_{fname} *f, size_t first) {{"
    );
    out.push_str("    (void)f; (void)first;\n");
    let mut bit = actions.len() - cursors;
    for (position, action) in actions.iter().enumerate().rev() {
        let _ = writeln!(out, "    if (first > {position}u) return;");
        match action {
            Cleanup::Defer(expr) => {
                bit -= 1;
                let _ = writeln!(out, "    if (f->hdr.defer_mask & (1ULL << {bit}u)) {{");
                let _ = writeln!(out, "        f->hdr.defer_mask &= ~(1ULL << {bit}u);");
                em.emit_defer_action(out, expr, "        ");
                out.push_str("    }\n");
            }
            Cleanup::Cursor(index) => {
                let _ = writeln!(out, "    pv_stream_finish(f->cursor[{index}].input);");
                let _ = writeln!(out, "    f->cursor[{index}].input = pv_null();");
            }
        }
    }
    out.push_str("}\n");
    let _ = writeln!(
        out,
        "static void prpl_unwind_{fname}(prpl_frame_{fname} *f) {{ prpl_unwind_to_{fname}(f, 0); }}\n"
    );
}

pub(crate) const FAULT_EXIT: &str = "prpl_generator_failed";

fn has_unbounded_loop(stmts: &[PirStmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        PirStmt::While { .. } | PirStmt::Forever { .. } => true,
        PirStmt::If {
            then_body,
            else_body,
            ..
        } => has_unbounded_loop(then_body) || has_unbounded_loop(else_body),
        PirStmt::ForRange { body, .. }
        | PirStmt::ForEach { body, .. }
        | PirStmt::ForRecordList { body, .. }
        | PirStmt::CapFor { body, .. }
        | PirStmt::MemLimit { body, .. } => has_unbounded_loop(body),
        PirStmt::Let { .. }
        | PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::Assign { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Defer(_)
        | PirStmt::Yield(_)
        | PirStmt::Return(_)
        | PirStmt::Print(_)
        | PirStmt::Assert { .. }
        | PirStmt::Exit(_)
        | PirStmt::Expr(_) => false,
    })
}

fn emit_step_fn(em: &mut ValEmitter<'_>, out: &mut String, func: &PirFn, has_defers: bool) {
    let fname = &func.name;
    let use_loop_scope = has_unbounded_loop(func.statements());
    let _ = writeln!(
        out,
        "static bool prpl_step_{fname}(void *raw_frame, prpl_val_t *yield_out) {{"
    );
    let _ = writeln!(
        out,
        "    prpl_frame_{fname} *f = (prpl_frame_{fname} *)raw_frame;"
    );
    out.push_str("    if (f->hdr.done) return false;\n    f->hdr.yielded = 0;\n");
    // A consumer can finish between two yields. Do not execute another
    // statement to close the frame, or enter a generator on take(0).
    let _ = writeln!(
        out,
        "    if (!yield_out) {{ f->hdr.done = 1; prpl_unwind_{fname}(f); return false; }}"
    );
    if has_defers {
        out.push_str(
            "    prpl_unwind_frame_t _guf;\n    memset(&_guf, 0, sizeof(_guf));\n    _guf.prev = g_prpl_unwind;\n    prpl_enter_frame(&_guf);\n    if (setjmp(_guf.jb) != 0) {\n        g_prpl_unwind = _guf.prev;\n",
        );
        let _ = writeln!(out, "        prpl_unwind_{fname}(f);");
        out.push_str("        f->hdr.done = 1;\n        prpl_rethrow_fault();\n        return false;\n    }\n");
    }
    if use_loop_scope {
        out.push_str("#ifndef PRPL_EMBEDDED_NO_STD\n    prpl_scope _coro_scope;\n    bool _coro_scope_open = false;\n    prpl_scope_begin(&_coro_scope);\n    _coro_scope_open = true;\n#endif\n");
    }
    out.push_str("    for (;;) {\n");
    ValEmitter::emit_fault_jump(out, "        ", FAULT_EXIT);
    out.push_str("    switch (f->hdr.state) {\n");

    let mut states_buf = String::new();
    let mut ctx = GenCtx {
        em,
        func,
        out: &mut states_buf,
        fname,
        next_state: 1,
        next_cursor: 0,
        loop_targets: None,
        next_range: 0,
        defer_idx: 0,
        has_defers,
        use_loop_scope,
    };
    ctx.emit_stmts(func.statements(), 0, None);
    out.push_str(&states_buf);

    let pop = if has_defers {
        "            g_prpl_unwind = _guf.prev;\n"
    } else {
        ""
    };
    let close_scope = if use_loop_scope {
        "#ifndef PRPL_EMBEDDED_NO_STD\n    if (_coro_scope_open && prpl_current_scope == &_coro_scope) { (void)prpl_scope_end(&_coro_scope, pv_null(), !g_prpl_in_fault); _coro_scope_open = false; }\n#endif\n"
    } else {
        ""
    };
    let _ = writeln!(
        out,
        "        default:\n{pop}{close_scope}            prpl_unwind_{fname}(f);\n            f->hdr.done = 1;\n            return false;\n    }}\n    }}\n#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n{FAULT_EXIT}: (void)0;\n#endif\n{pop}{close_scope}    prpl_unwind_{fname}(f);\n    f->hdr.done = 1;\n    if (g_prpl_in_fault) prpl_rethrow_fault();\n    return false;\n}}\n"
    );
}

fn emit_ctor_fn(out: &mut String, func: &PirFn, package: Option<usize>) {
    let fname = &func.name;
    if let Some(index) = package {
        let _ = writeln!(
            out,
            "static bool prpl_resume_{fname}(void *frame, prpl_val_t *item) {{
    size_t caller = prpl_package_id;
    prpl_package_id = {index};
    bool yielded = prpl_step_{fname}(frame, item);
    prpl_package_id = caller;
    return yielded;
}}"
        );
    }
    let _ = writeln!(
        out,
        "static prpl_val_t prpl_fn_{fname}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv) {{"
    );
    out.push_str("    (void)_env; (void)_argc; (void)_argv;\n");
    if let Some(index) = package {
        let _ = writeln!(
            out,
            "    size_t caller = prpl_package_id; prpl_package_id = {index};"
        );
    }
    let _ = writeln!(
        out,
        "    prpl_frame_{fname} *f = (prpl_frame_{fname} *)prpl_rt_alloc(sizeof(prpl_frame_{fname}));"
    );
    if func.param_defaults.iter().any(Option::is_some) {
        out.push_str("    f->argc = _argc;\n");
    }
    for (idx, (p, _)) in func.params.iter().enumerate() {
        if func.has_rest_param && idx + 1 == func.params.len() {
            let _ = writeln!(out, "    f->prpl_v_{p} = pv_list_new();");
            let _ = writeln!(
                out,
                "    for (int i = {idx}; i < _argc; ++i) pv_list_push_mut(f->prpl_v_{p}.as.list, _argv[i]);"
            );
            continue;
        }
        let _ = writeln!(
            out,
            "    f->prpl_v_{p} = ({idx} < _argc) ? pv_share(_argv[{idx}]) : pv_null();"
        );
    }
    if package.is_some() {
        let _ = writeln!(
            out,
            "    prpl_val_t stream = pv_stream_new(f, sizeof(*f), prpl_promote_{fname}, prpl_resume_{fname});\n    prpl_package_id = caller;\n    return stream;\n}}\n"
        );
    } else {
        let _ = writeln!(
            out,
            "    return pv_stream_new(f, sizeof(*f), prpl_promote_{fname}, prpl_step_{fname});\n}}\n"
        );
    }
}

struct GenCtx<'a, 'b> {
    em: &'a mut ValEmitter<'b>,
    func: &'a PirFn,
    out: &'a mut String,
    fname: &'a str,
    next_state: u32,
    next_cursor: usize,
    loop_targets: Option<(u32, u32, usize)>,
    next_range: usize,
    defer_idx: usize,
    has_defers: bool,
    use_loop_scope: bool,
}

impl GenCtx<'_, '_> {
    fn alloc_state(&mut self) -> u32 {
        let s = self.next_state;
        self.next_state += 1;
        s
    }

    fn cleanup_position(&self) -> usize {
        self.defer_idx + self.next_cursor
    }

    fn emit_scope_exit(&mut self, first: usize) {
        if self.cleanup_position() > first {
            let _ = writeln!(
                self.out,
                "            prpl_unwind_to_{}(f, {first});",
                self.fname
            );
        }
    }

    fn emit_loop_body(&mut self, body: &[PirStmt], entry: u32, next: u32, exit: u32) {
        let outer = self
            .loop_targets
            .replace((next, exit, self.cleanup_position()));
        self.emit_stmts(body, entry, Some(next));
        self.loop_targets = outer;
    }

    fn emit_jump(&mut self, skip: bool) {
        // C continue/break would restart the dispatch loop at the same state.
        let (next, exit, first) = self.loop_targets.expect("checked loop jump");
        self.emit_scope_exit(first);
        let target = if skip { next } else { exit };
        let _ = writeln!(self.out, "            f->hdr.state = {target}; continue;");
    }

    fn emit_stmts(&mut self, stmts: &[PirStmt], entry_state: u32, after_state: Option<u32>) {
        let first = self.cleanup_position();
        let _ = writeln!(self.out, "        case {entry_state}: {{");
        if entry_state == 0 {
            self.em.emit_parameter_setup(self.out, self.func, "f->argc");
        }
        let pad = "            ";
        let pop = if self.has_defers {
            "            g_prpl_unwind = _guf.prev;\n"
        } else {
            ""
        };
        for stmt in stmts {
            match stmt {
                PirStmt::Skip => self.emit_jump(true),
                PirStmt::Stop => self.emit_jump(false),
                PirStmt::Defer(_) => {
                    let bit = self.defer_idx;
                    self.defer_idx += 1;
                    let _ = writeln!(self.out, "{pad}f->hdr.defer_mask |= (1ULL << {bit}U);");
                }
                PirStmt::Yield(yexpr) => self.emit_yield(yexpr, pad, pop),
                PirStmt::While { cond, body } => self.emit_while(cond, body),
                PirStmt::Forever { body } => self.emit_forever(body),
                PirStmt::ForRecordList {
                    var,
                    list_var,
                    record_name,
                    body,
                } => {
                    let ty =
                        prpl_types::Ty::List(Box::new(prpl_types::Ty::Record(record_name.clone())));
                    let input = PirExpr::Var(list_var.clone(), ty);
                    self.emit_for_each(std::slice::from_ref(var), &input, body);
                }
                PirStmt::ForEach {
                    pat_names,
                    iter,
                    body,
                    ..
                } => self.emit_for_each(pat_names, iter, body),
                PirStmt::ForRange {
                    var,
                    start,
                    end,
                    inclusive,
                    body,
                } => self.emit_for_range(var, start, end, *inclusive, body),
                PirStmt::If {
                    cond,
                    then_body,
                    else_body,
                } => self.emit_if(cond, then_body, else_body),
                PirStmt::Let { name, value, .. } => {
                    let rv = self.em.emit_expr(self.out, value, pad);
                    let _ = writeln!(self.out, "{pad}f->prpl_v_{name} = pv_clone({rv});");
                }
                other => self.em.emit_stmt(self.out, other, 3, true),
            }
            ValEmitter::emit_fault_jump(self.out, pad, FAULT_EXIT);
        }
        self.emit_scope_end(first, after_state, pad, pop);
    }

    fn emit_yield(&mut self, expr: &PirExpr, pad: &str, pop: &str) {
        let value = self.em.emit_expr(self.out, expr, pad);
        let resume = self.alloc_state();
        let _ = writeln!(self.out, "{pad}*yield_out = {value};");
        ValEmitter::emit_fault_jump(self.out, pad, FAULT_EXIT);
        if self.use_loop_scope {
            let fname = self.fname;
            let _ = writeln!(
                self.out,
                "#ifndef PRPL_EMBEDDED_NO_STD\n{pad}if (_coro_scope_open) {{ prpl_promote_{fname}(f); *yield_out = prpl_scope_end(&_coro_scope, *yield_out, true); _coro_scope_open = false; }}\n#endif"
            );
        }
        let _ = writeln!(
            self.out,
            "{pad}f->hdr.yielded = 1;\n{pad}f->hdr.state = {resume};\n{pop}{pad}return true;\n        }}"
        );
        let _ = writeln!(self.out, "        case {resume}: {{");
    }

    fn emit_scope_end(&mut self, first: usize, after_state: Option<u32>, pad: &str, pop: &str) {
        if let Some(target) = after_state {
            self.emit_scope_exit(first);
            let _ = writeln!(
                self.out,
                "{pad}f->hdr.state = {target};\n{pad}continue;\n        }}"
            );
        } else {
            let fname = self.fname;
            let close_scope = if self.use_loop_scope {
                "#ifndef PRPL_EMBEDDED_NO_STD\n            if (_coro_scope_open && prpl_current_scope == &_coro_scope) { (void)prpl_scope_end(&_coro_scope, pv_null(), !g_prpl_in_fault); _coro_scope_open = false; }\n#endif\n"
            } else {
                ""
            };
            let _ = writeln!(
                self.out,
                "{pop}{close_scope}{pad}prpl_unwind_{fname}(f);\n{pad}f->hdr.done = 1;\n{pad}f->hdr.state = 0xFFFFu;\n{pad}if (g_prpl_in_fault) prpl_rethrow_fault();\n{pad}return false;\n        }}"
            );
        }
    }

    fn emit_if(&mut self, cond: &PirExpr, then_body: &[PirStmt], else_body: &[PirStmt]) {
        let pad = "            ";
        let cv = self.em.emit_expr(self.out, cond, pad);
        let then_st = self.alloc_state();
        let else_st = self.alloc_state();
        let join_st = self.alloc_state();
        let false_target = if else_body.is_empty() {
            join_st
        } else {
            else_st
        };
        let _ = writeln!(
            self.out,
            "{pad}f->hdr.state = pv_truthy({cv}) ? {then_st}u : {false_target}u;\n{pad}continue;\n        }}"
        );
        self.emit_stmts(then_body, then_st, Some(join_st));
        if !else_body.is_empty() {
            self.emit_stmts(else_body, else_st, Some(join_st));
        }
        let _ = writeln!(self.out, "        case {join_st}: {{");
    }

    fn emit_rotate_scope(&mut self, pad: &str) {
        if self.use_loop_scope {
            let fname = self.fname;
            let _ = writeln!(
                self.out,
                "#ifndef PRPL_EMBEDDED_NO_STD\n{pad}if (_coro_scope_open) {{ prpl_promote_{fname}(f); (void)prpl_scope_end(&_coro_scope, pv_null(), true); prpl_scope_begin(&_coro_scope); }}\n#endif"
            );
        }
    }

    fn emit_while(&mut self, cond: &PirExpr, body: &[PirStmt]) {
        let pad = "            ";
        let head_st = self.alloc_state();
        let exit_st = self.alloc_state();
        let _ = writeln!(
            self.out,
            "{pad}f->hdr.state = {head_st};\n{pad}continue;\n        }}"
        );
        let _ = writeln!(self.out, "        case {head_st}: {{");
        self.emit_rotate_scope(pad);
        let cv = self.em.emit_expr(self.out, cond, pad);
        let body_st = self.alloc_state();
        let _ = writeln!(
            self.out,
            "{pad}if (!pv_truthy({cv})) {{ f->hdr.state = {exit_st}; continue; }}\n{pad}f->hdr.state = {body_st};\n{pad}continue;\n        }}"
        );
        self.emit_loop_body(body, body_st, head_st, exit_st);
        let _ = writeln!(self.out, "        case {exit_st}: {{");
    }

    fn emit_forever(&mut self, body: &[PirStmt]) {
        let pad = "            ";
        let head_st = self.alloc_state();
        let body_st = self.alloc_state();
        let exit_st = self.alloc_state();
        let _ = writeln!(
            self.out,
            "{pad}f->hdr.state = {head_st};\n{pad}continue;\n        }}"
        );
        let _ = writeln!(self.out, "        case {head_st}: {{");
        self.emit_rotate_scope(pad);
        let _ = writeln!(
            self.out,
            "{pad}f->hdr.state = {body_st};\n{pad}continue;\n        }}"
        );
        self.emit_loop_body(body, body_st, head_st, exit_st);
        let _ = writeln!(self.out, "        case {exit_st}: {{");
    }

    fn emit_for_each(&mut self, names: &[String], iter: &PirExpr, body: &[PirStmt]) {
        let head = self.alloc_state();
        let visit = self.alloc_state();
        let exit = self.alloc_state();
        let slot = self.next_cursor;
        self.next_cursor += 1;
        let input = self.em.emit_expr(self.out, iter, "            ");
        let _ = writeln!(
            self.out,
            "            f->cursor[{slot}] = (prpl_generator_cursor){{.input = pv_stream_open({input})}};
            f->hdr.state = {head};
            continue;
        }}
        case {head}: {{
            prpl_val_t item;
            if (!prpl_generator_next(&f->cursor[{slot}], &item)) {{
                pv_stream_finish(f->cursor[{slot}].input);
                f->cursor[{slot}].input = pv_null();
                f->hdr.state = {exit};
                continue;
            }}"
        );
        if let Some(name) = names.first() {
            let _ = writeln!(self.out, "            f->prpl_v_{name} = item;");
        }
        let _ = writeln!(
            self.out,
            "            f->hdr.state = {visit}; continue;
        }}"
        );
        self.emit_loop_body(body, visit, head, exit);
        let _ = writeln!(
            self.out,
            "        case {exit}: {{\n            pv_stream_finish(f->cursor[{slot}].input);\n            f->cursor[{slot}].input = pv_null();"
        );
    }

    fn emit_for_range(
        &mut self,
        var: &str,
        start: &PirExpr,
        end: &PirExpr,
        inclusive: bool,
        body: &[PirStmt],
    ) {
        let pad = "            ";
        let exit_cmp = if inclusive { ">" } else { ">=" };
        let slot = self.next_range;
        self.next_range += 1;
        let sv = self.em.emit_expr(self.out, start, pad);
        let _ = writeln!(self.out, "{pad}f->_loop_cur[{slot}] = ({sv}).as.i;");
        let ev = self.em.emit_expr(self.out, end, pad);
        let head_st = self.alloc_state();
        let body_st = self.alloc_state();
        let step_st = self.alloc_state();
        let exit_st = self.alloc_state();
        let _ = writeln!(
            self.out,
            "{pad}f->_loop_end[{slot}] = ({ev}).as.i;\n{pad}f->hdr.state = {head_st};\n{pad}continue;\n        }}"
        );
        let _ = writeln!(
            self.out,
            "        case {head_st}: {{\n{pad}if (f->_loop_cur[{slot}] {exit_cmp} f->_loop_end[{slot}]) {{ f->hdr.state = {exit_st}; continue; }}\n{pad}f->prpl_v_{var} = pv_int(f->_loop_cur[{slot}]);\n{pad}f->hdr.state = {body_st};\n{pad}continue;\n        }}"
        );
        self.emit_loop_body(body, body_st, step_st, exit_st);
        let _ = writeln!(
            self.out,
            "        case {step_st}: {{\n{pad}if (f->_loop_cur[{slot}] == f->_loop_end[{slot}]) {{ f->hdr.state = {exit_st}; continue; }}\n{pad}f->_loop_cur[{slot}] += 1;\n{pad}f->hdr.state = {head_st};\n{pad}continue;\n        }}"
        );
        let _ = writeln!(self.out, "        case {exit_st}: {{");
    }
}

fn collect_gen_vars<'a>(
    stmts: &'a [PirStmt],
    locals: &mut BTreeSet<String>,
    defers: &mut Vec<Cleanup<'a>>,
    cursors: &mut usize,
    ranges: &mut usize,
) {
    for s in stmts {
        match s {
            PirStmt::Let { name, .. } => {
                locals.insert(name.clone());
            }
            PirStmt::LetPattern { names, .. } => locals.extend(names.iter().cloned()),
            PirStmt::Defer(e) => defers.push(Cleanup::Defer(e)),
            PirStmt::ForRecordList { var, body, .. } => {
                defers.push(Cleanup::Cursor(*cursors));
                *cursors += 1;
                locals.insert(var.clone());
                collect_gen_vars(body, locals, defers, cursors, ranges);
            }
            PirStmt::ForEach {
                pat_names, body, ..
            } => {
                defers.push(Cleanup::Cursor(*cursors));
                *cursors += 1;
                locals.extend(pat_names.iter().cloned());
                collect_gen_vars(body, locals, defers, cursors, ranges);
            }
            PirStmt::ForRange { var, body, .. } => {
                *ranges += 1;
                locals.insert(var.clone());
                collect_gen_vars(body, locals, defers, cursors, ranges);
            }
            PirStmt::While { body, .. } | PirStmt::Forever { body } => {
                collect_gen_vars(body, locals, defers, cursors, ranges);
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                collect_gen_vars(then_body, locals, defers, cursors, ranges);
                collect_gen_vars(else_body, locals, defers, cursors, ranges);
            }
            PirStmt::LoadCsv { .. }
            | PirStmt::Assign { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Yield(_)
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
    }
}

#[cfg(test)]
#[path = "emit_coro_tests.rs"]
mod tests;
