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

    emit_unwinder(em, out, fname, &defers);
    emit_step_fn(em, out, func, !defers.is_empty());

    em.frame_prefix = saved_frame;
    em.local_vars = saved_locals;

    emit_ctor_fn(out, func);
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

fn emit_unwinder(em: &mut ValEmitter<'_>, out: &mut String, fname: &str, defers: &[&PirExpr]) {
    let _ = writeln!(
        out,
        "static void prpl_unwind_{fname}(prpl_frame_{fname} *f) {{"
    );
    out.push_str("    (void)f;\n");
    if !defers.is_empty() {
        out.push_str("    for (int _bit = 63; _bit >= 0; --_bit) {\n");
        out.push_str("        if ((f->hdr.defer_mask & (1ULL << (unsigned)_bit)) != 0ULL) {\n");
        out.push_str("            f->hdr.defer_mask &= ~(1ULL << (unsigned)_bit);\n");
        out.push_str("            switch (_bit) {\n");
        for (bit, dexpr) in defers.iter().enumerate() {
            let _ = writeln!(out, "                case {bit}: {{");
            em.emit_defer_action(out, dexpr, "                    ");
            out.push_str("                    break;\n                }\n");
        }
        out.push_str("                default: break;\n            }\n        }\n    }\n");
    }
    out.push_str("}\n\n");
}

fn emit_step_fn(em: &mut ValEmitter<'_>, out: &mut String, func: &PirFn, has_defers: bool) {
    let fname = &func.name;
    let _ = writeln!(
        out,
        "static bool prpl_step_{fname}(void *raw_frame, prpl_val_t *yield_out) {{"
    );
    let _ = writeln!(
        out,
        "    prpl_frame_{fname} *f = (prpl_frame_{fname} *)raw_frame;"
    );
    out.push_str("    (void)yield_out;\n    f->hdr.yielded = 0;\n");
    if has_defers {
        out.push_str(
            "    prpl_unwind_frame_t _guf;\n    memset(&_guf, 0, sizeof(_guf));\n    _guf.prev = g_prpl_unwind;\n    g_prpl_unwind = &_guf;\n    if (setjmp(_guf.jb) != 0) {\n        g_prpl_unwind = _guf.prev;\n",
        );
        let _ = writeln!(out, "        prpl_unwind_{fname}(f);");
        out.push_str("        f->hdr.done = 1;\n        prpl_rethrow_fault();\n        return false;\n    }\n");
    }
    out.push_str("    for (;;) {\n#ifdef __wasm__\n    if (g_prpl_in_fault) break;\n#endif\n    switch (f->hdr.state) {\n");

    let mut states_buf = String::new();
    let mut ctx = GenCtx {
        em,
        out: &mut states_buf,
        fname,
        next_state: 1,
        next_cursor: 0,
        next_range: 0,
        defer_idx: 0,
        has_defers,
    };
    ctx.emit_stmts(&func.body, 0, None);
    out.push_str(&states_buf);

    let pop = if has_defers {
        "            g_prpl_unwind = _guf.prev;\n"
    } else {
        ""
    };
    let _ = writeln!(
        out,
        "        default:\n{pop}            prpl_unwind_{fname}(f);\n            f->hdr.done = 1;\n            return false;\n    }}\n    }}\n{pop}    prpl_unwind_{fname}(f);\n    f->hdr.done = 1;\n    if (g_prpl_in_fault) prpl_rethrow_fault();\n    return false;\n}}\n"
    );
}

fn emit_ctor_fn(out: &mut String, func: &PirFn) {
    let fname = &func.name;
    let _ = writeln!(
        out,
        "static prpl_val_t prpl_fn_{fname}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv) {{"
    );
    out.push_str("    (void)_env; (void)_argc; (void)_argv;\n");
    let _ = writeln!(
        out,
        "    prpl_frame_{fname} *f = (prpl_frame_{fname} *)prpl_rt_alloc(sizeof(prpl_frame_{fname}));"
    );
    for (idx, (p, _)) in func.params.iter().enumerate() {
        let _ = writeln!(
            out,
            "    f->prpl_v_{p} = ({idx} < _argc) ? pv_share(_argv[{idx}]) : pv_null();"
        );
    }
    let _ = writeln!(
        out,
        "    return pv_stream_new(f, sizeof(*f), prpl_promote_{fname}, prpl_step_{fname});\n}}\n"
    );
}

struct GenCtx<'a, 'b> {
    em: &'a mut ValEmitter<'b>,
    out: &'a mut String,
    fname: &'a str,
    next_state: u32,
    next_cursor: usize,
    next_range: usize,
    defer_idx: usize,
    has_defers: bool,
}

impl GenCtx<'_, '_> {
    fn alloc_state(&mut self) -> u32 {
        let s = self.next_state;
        self.next_state += 1;
        s
    }

    fn emit_stmts(&mut self, stmts: &[PirStmt], entry_state: u32, after_state: Option<u32>) {
        let _ = writeln!(self.out, "        case {entry_state}: {{");
        let pad = "            ";
        let pop = if self.has_defers {
            "            g_prpl_unwind = _guf.prev;\n"
        } else {
            ""
        };
        for stmt in stmts {
            match stmt {
                PirStmt::Defer(_) => {
                    let bit = self.defer_idx;
                    self.defer_idx += 1;
                    let _ = writeln!(self.out, "{pad}f->hdr.defer_mask |= (1ULL << {bit}U);");
                }
                PirStmt::Yield(yexpr) => {
                    let yv = self.em.emit_expr(self.out, yexpr, pad);
                    let resume = self.alloc_state();
                    let _ = writeln!(
                        self.out,
                        "{pad}if (yield_out) *yield_out = {yv};\n{pad}f->hdr.yielded = 1;\n{pad}f->hdr.state = {resume};\n{pop}{pad}return true;\n        }}"
                    );
                    let _ = writeln!(self.out, "        case {resume}: {{");
                }
                PirStmt::While { cond, body } => self.emit_while(cond, body),
                PirStmt::Forever { body } => self.emit_forever(body),
                PirStmt::ForRecordList {
                    var,
                    list_var,
                    record_name,
                    body,
                } => {
                    let ty =
                        prpl_check::Ty::List(Box::new(prpl_check::Ty::Record(record_name.clone())));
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
                    body,
                } => self.emit_for_range(var, start, end, body),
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
        }
        if let Some(target) = after_state {
            let _ = writeln!(
                self.out,
                "{pad}f->hdr.state = {target};\n{pad}continue;\n        }}"
            );
        } else {
            let fname = self.fname;
            let _ = writeln!(
                self.out,
                "{pop}{pad}prpl_unwind_{fname}(f);\n{pad}f->hdr.done = 1;\n{pad}f->hdr.state = 0xFFFFu;\n{pad}return false;\n        }}"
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

    fn emit_while(&mut self, cond: &PirExpr, body: &[PirStmt]) {
        let pad = "            ";
        let head_st = self.alloc_state();
        let exit_st = self.alloc_state();
        let _ = writeln!(
            self.out,
            "{pad}f->hdr.state = {head_st};\n{pad}continue;\n        }}"
        );
        let _ = writeln!(self.out, "        case {head_st}: {{");
        let cv = self.em.emit_expr(self.out, cond, pad);
        let body_st = self.alloc_state();
        let _ = writeln!(
            self.out,
            "{pad}if (!pv_truthy({cv})) {{ f->hdr.state = {exit_st}; continue; }}\n{pad}f->hdr.state = {body_st};\n{pad}continue;\n        }}"
        );
        self.emit_stmts(body, body_st, Some(head_st));
        let _ = writeln!(self.out, "        case {exit_st}: {{");
    }

    fn emit_forever(&mut self, body: &[PirStmt]) {
        let pad = "            ";
        let body_st = self.alloc_state();
        let _ = writeln!(
            self.out,
            "{pad}f->hdr.state = {body_st};\n{pad}continue;\n        }}"
        );
        self.emit_stmts(body, body_st, Some(body_st));
        let exit_st = self.alloc_state();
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
            "            f->cursor[{slot}] = (prpl_generator_cursor){{.input = {input}}};
            f->hdr.state = {head};
            continue;
        }}
        case {head}: {{
            prpl_val_t item;
            if (!prpl_generator_next(&f->cursor[{slot}], &item)) {{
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
        self.emit_stmts(body, visit, Some(head));
        let _ = writeln!(self.out, "        case {exit}: {{");
    }

    fn emit_for_range(&mut self, var: &str, start: &PirExpr, end: &PirExpr, body: &[PirStmt]) {
        let pad = "            ";
        let slot = self.next_range;
        self.next_range += 1;
        let sv = self.em.emit_expr(self.out, start, pad);
        let ev = self.em.emit_expr(self.out, end, pad);
        let head_st = self.alloc_state();
        let body_st = self.alloc_state();
        let step_st = self.alloc_state();
        let exit_st = self.alloc_state();
        let _ = writeln!(
            self.out,
            "{pad}f->_loop_cur[{slot}] = ({sv}).as.i;\n{pad}f->_loop_end[{slot}] = ({ev}).as.i;\n{pad}f->hdr.state = {head_st};\n{pad}continue;\n        }}"
        );
        let _ = writeln!(
            self.out,
            "        case {head_st}: {{\n{pad}if (f->_loop_cur[{slot}] >= f->_loop_end[{slot}]) {{ f->hdr.state = {exit_st}; continue; }}\n{pad}f->prpl_v_{var} = pv_int(f->_loop_cur[{slot}]);\n{pad}f->hdr.state = {body_st};\n{pad}continue;\n        }}"
        );
        self.emit_stmts(body, body_st, Some(step_st));
        let _ = writeln!(
            self.out,
            "        case {step_st}: {{\n{pad}f->_loop_cur[{slot}] += 1;\n{pad}f->hdr.state = {head_st};\n{pad}continue;\n        }}"
        );
        let _ = writeln!(self.out, "        case {exit_st}: {{");
    }
}

fn collect_gen_vars<'a>(
    stmts: &'a [PirStmt],
    locals: &mut BTreeSet<String>,
    defers: &mut Vec<&'a PirExpr>,
    cursors: &mut usize,
    ranges: &mut usize,
) {
    for s in stmts {
        match s {
            PirStmt::Let { name, .. } => {
                locals.insert(name.clone());
            }
            PirStmt::Defer(e) => defers.push(e),
            PirStmt::ForRecordList { var, body, .. } => {
                *cursors += 1;
                locals.insert(var.clone());
                collect_gen_vars(body, locals, defers, cursors, ranges);
            }
            PirStmt::ForEach {
                pat_names, body, ..
            } => {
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
            _ => {}
        }
    }
}
