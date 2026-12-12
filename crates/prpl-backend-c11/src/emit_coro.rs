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
    collect_gen_vars(&func.body, &mut locals, &mut defers);
    for (p, _) in &func.params {
        locals.remove(p);
    }

    emit_frame_struct(out, func, &locals);

    let saved_frame = em.frame_prefix.take();
    em.frame_prefix = Some("f->".to_owned());
    let saved_locals = std::mem::take(&mut em.local_vars);
    let mut all_vars: BTreeSet<String> = func.params.iter().map(|(n, _)| n.clone()).collect();
    all_vars.extend(locals.iter().cloned());
    em.local_vars = vec![all_vars];

    emit_unwinder(em, out, fname, &defers);
    emit_step_fn(em, out, func, !defers.is_empty());

    em.frame_prefix = saved_frame;
    em.local_vars = saved_locals;

    emit_ctor_fn(out, func);
}

fn emit_frame_struct(out: &mut String, func: &PirFn, locals: &BTreeSet<String>) {
    let fname = &func.name;
    let _ = writeln!(out, "typedef struct prpl_frame_{fname} {{");
    out.push_str("    prpl_task_hdr_t hdr;\n");
    for (p, _) in &func.params {
        let _ = writeln!(out, "    prpl_val_t prpl_v_{p};");
    }
    for l in locals {
        let _ = writeln!(out, "    prpl_val_t prpl_v_{l};");
    }
    out.push_str("    int64_t _loop_cur;\n    int64_t _loop_end;\n");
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

    let mut next_state = 1u32;
    let mut defer_idx = 0usize;
    let mut states_buf = String::new();
    emit_gen_stmts(
        em,
        &mut states_buf,
        fname,
        &func.body,
        0,
        None,
        &mut next_state,
        &mut defer_idx,
        has_defers,
    );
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
            "    f->prpl_v_{p} = ({idx} < _argc) ? _argv[{idx}] : pv_null();"
        );
    }
    let _ = writeln!(out, "    return pv_stream_new(f, prpl_step_{fname});\n}}\n");
}

#[allow(clippy::too_many_arguments)]
fn emit_gen_stmts(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    fname: &str,
    stmts: &[PirStmt],
    entry_state: u32,
    after_state: Option<u32>,
    next_state: &mut u32,
    defer_idx: &mut usize,
    has_defers: bool,
) {
    let _ = writeln!(out, "        case {entry_state}: {{");
    let pad = "            ";
    let pop = if has_defers {
        "            g_prpl_unwind = _guf.prev;\n"
    } else {
        ""
    };
    for stmt in stmts {
        match stmt {
            PirStmt::Defer(_) => {
                let bit = *defer_idx;
                *defer_idx += 1;
                let _ = writeln!(out, "{pad}f->hdr.defer_mask |= (1ULL << {bit}U);");
            }
            PirStmt::Yield(yexpr) => {
                let yv = em.emit_expr(out, yexpr, pad);
                let resume = *next_state;
                *next_state += 1;
                let _ = writeln!(
                    out,
                    "{pad}if (yield_out) *yield_out = {yv};\n{pad}f->hdr.yielded = 1;\n{pad}f->hdr.state = {resume};\n{pop}{pad}return true;\n        }}"
                );
                let _ = writeln!(out, "        case {resume}: {{");
            }
            PirStmt::While { cond, body } => {
                emit_gen_while(
                    em, out, fname, cond, body, next_state, defer_idx, has_defers,
                );
            }
            PirStmt::Forever { body } => {
                emit_gen_forever(em, out, fname, body, next_state, defer_idx, has_defers);
            }
            PirStmt::ForRange {
                var,
                start,
                end,
                body,
            } => {
                emit_gen_for_range(
                    em, out, fname, var, start, end, body, next_state, defer_idx, has_defers,
                );
            }
            PirStmt::Let { name, value, .. } => {
                let rv = em.emit_expr(out, value, pad);
                let _ = writeln!(out, "{pad}f->prpl_v_{name} = pv_clone({rv});");
            }
            other => em.emit_stmt(out, other, 3, true),
        }
    }
    if let Some(target) = after_state {
        let _ = writeln!(
            out,
            "{pad}f->hdr.state = {target};\n{pad}continue;\n        }}"
        );
    } else {
        let _ = writeln!(
            out,
            "{pop}{pad}prpl_unwind_{fname}(f);\n{pad}f->hdr.done = 1;\n{pad}f->hdr.state = 0xFFFFu;\n{pad}return false;\n        }}"
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_gen_while(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    fname: &str,
    cond: &PirExpr,
    body: &[PirStmt],
    next_state: &mut u32,
    defer_idx: &mut usize,
    has_defers: bool,
) {
    let pad = "            ";
    let head_st = *next_state;
    *next_state += 1;
    let exit_st = *next_state;
    *next_state += 1;
    let _ = writeln!(
        out,
        "{pad}f->hdr.state = {head_st};\n{pad}continue;\n        }}"
    );
    let _ = writeln!(out, "        case {head_st}: {{");
    let cv = em.emit_expr(out, cond, pad);
    let body_st = *next_state;
    *next_state += 1;
    let _ = writeln!(
        out,
        "{pad}if (!pv_truthy({cv})) {{ f->hdr.state = {exit_st}; continue; }}\n{pad}f->hdr.state = {body_st};\n{pad}continue;\n        }}"
    );
    emit_gen_stmts(
        em,
        out,
        fname,
        body,
        body_st,
        Some(head_st),
        next_state,
        defer_idx,
        has_defers,
    );
    let _ = writeln!(out, "        case {exit_st}: {{");
}

#[allow(clippy::too_many_arguments)]
fn emit_gen_forever(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    fname: &str,
    body: &[PirStmt],
    next_state: &mut u32,
    defer_idx: &mut usize,
    has_defers: bool,
) {
    let pad = "            ";
    let body_st = *next_state;
    *next_state += 1;
    let _ = writeln!(
        out,
        "{pad}f->hdr.state = {body_st};\n{pad}continue;\n        }}"
    );
    emit_gen_stmts(
        em,
        out,
        fname,
        body,
        body_st,
        Some(body_st),
        next_state,
        defer_idx,
        has_defers,
    );
    let exit_st = *next_state;
    *next_state += 1;
    let _ = writeln!(out, "        case {exit_st}: {{");
}

#[allow(clippy::too_many_arguments)]
fn emit_gen_for_range(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    fname: &str,
    var: &str,
    start: &PirExpr,
    end: &PirExpr,
    body: &[PirStmt],
    next_state: &mut u32,
    defer_idx: &mut usize,
    has_defers: bool,
) {
    let pad = "            ";
    let sv = em.emit_expr(out, start, pad);
    let ev = em.emit_expr(out, end, pad);
    let head_st = *next_state;
    *next_state += 1;
    let body_st = *next_state;
    *next_state += 1;
    let step_st = *next_state;
    *next_state += 1;
    let exit_st = *next_state;
    *next_state += 1;
    let _ = writeln!(
        out,
        "{pad}f->_loop_cur = ({sv}).as.i;\n{pad}f->_loop_end = ({ev}).as.i;\n{pad}f->hdr.state = {head_st};\n{pad}continue;\n        }}"
    );
    let _ = writeln!(
        out,
        "        case {head_st}: {{\n{pad}if (f->_loop_cur >= f->_loop_end) {{ f->hdr.state = {exit_st}; continue; }}\n{pad}f->prpl_v_{var} = pv_int(f->_loop_cur);\n{pad}f->hdr.state = {body_st};\n{pad}continue;\n        }}"
    );
    emit_gen_stmts(
        em,
        out,
        fname,
        body,
        body_st,
        Some(step_st),
        next_state,
        defer_idx,
        has_defers,
    );
    let _ = writeln!(
        out,
        "        case {step_st}: {{\n{pad}f->_loop_cur += 1;\n{pad}f->hdr.state = {head_st};\n{pad}continue;\n        }}"
    );
    let _ = writeln!(out, "        case {exit_st}: {{");
}

fn collect_gen_vars<'a>(
    stmts: &'a [PirStmt],
    locals: &mut BTreeSet<String>,
    defers: &mut Vec<&'a PirExpr>,
) {
    for s in stmts {
        match s {
            PirStmt::Let { name, .. } => {
                locals.insert(name.clone());
            }
            PirStmt::Defer(e) => defers.push(e),
            PirStmt::ForRange { var, body, .. } => {
                locals.insert(var.clone());
                collect_gen_vars(body, locals, defers);
            }
            PirStmt::While { body, .. } | PirStmt::Forever { body } => {
                collect_gen_vars(body, locals, defers);
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                collect_gen_vars(then_body, locals, defers);
                collect_gen_vars(else_body, locals, defers);
            }
            _ => {}
        }
    }
}
