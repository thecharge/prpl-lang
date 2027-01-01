//! Stackless C11 state-machine emitter (`Task 6.7`):
//! lowers `MayWait` functions (`defer`, `yield` generators, `cap` loops) to
//! `prpl_task_hdr_t`, `switch (frame->hdr.state)`, MSB→LSB reverse `defer_mask`
//! unwinding on return/error/`MemoryError`/cancel/fault, and bootstrap trampoline.

use crate::{c_type, emit_expr_with_prefix};
use prpl_pir::{PirExpr, PirFn, PirStmt};
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// Minimal strict-C11 stackless coroutine header and bootstrap trampoline.
pub const STATE_MACHINE_RUNTIME: &str = include_str!("../c_src/state_machine.c");

// Only a leading group of unconditional, infallible cleanups can be
// registered on frame entry. Calls, checked arithmetic and lexical cleanup
// use the value emitter with a real unwind chain.
pub(crate) fn can_use_frame(func: &PirFn) -> bool {
    let mut names: BTreeSet<_> = func.params.iter().map(|(name, _)| name.as_str()).collect();
    let mut body = func.body.as_slice();
    while let Some((PirStmt::Defer(expr), rest)) = body.split_first() {
        if !crate::emit_val::literal_cleanup(expr) {
            return false;
        }
        body = rest;
    }
    func.body.len() - body.len() <= u64::BITS as usize && frame_body(body, &mut names)
}

fn frame_body<'a>(stmts: &'a [PirStmt], names: &mut BTreeSet<&'a str>) -> bool {
    stmts.iter().all(|stmt| match stmt {
        PirStmt::Yield(PirExpr::Int(_)) => true,
        PirStmt::Yield(PirExpr::Var(name, prpl_check::Ty::Int)) => names.contains(name.as_str()),
        PirStmt::If { cond, then_body, else_body } => (
            matches!(cond, PirExpr::Bool(_)) || matches!(cond, PirExpr::Var(name, prpl_check::Ty::Bool) if names.contains(name.as_str()))
         ) && frame_body(then_body, names) && frame_body(else_body, names),
        PirStmt::ForRange { var, start: PirExpr::Int(_), end: PirExpr::Int(_), inclusive: false, body } =>
            names.insert(var) && frame_body(body, names),
        PirStmt::Let { .. }
        | PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::Assign { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::ForRange { .. }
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

/// Emit a stackless state-machine frame struct, MSB→LSB `defer_mask` unwinder,
/// step function (`switch (frame->hdr.state)`), and synchronous wrapper for `func`.
pub fn emit_may_wait_fn(out: &mut String, func: &PirFn) {
    let defers: Vec<_> = func
        .body
        .iter()
        .filter_map(|s| match s {
            PirStmt::Defer(e) => Some(e),
            _ => None,
        })
        .collect();
    let mut code = Steps::default();
    code.block(&func.body);
    emit_frame_and_unwinder(out, func, &defers, &code.fields);
    emit_step_switch(out, &func.name, defers.len(), &code);
    emit_sync_wrapper(out, func);
}

fn emit_frame_and_unwinder(out: &mut String, func: &PirFn, defers: &[&PirExpr], fields: &str) {
    let fname = &func.name;
    let _ = writeln!(out, "typedef struct prpl_frame_{fname} {{");
    out.push_str("    prpl_task_hdr_t hdr;\n");
    for (pname, pty) in &func.params {
        let _ = writeln!(out, "    {} prpl_v_{pname};", c_type(pty));
    }
    out.push_str(fields);
    let ret_c = c_type(&func.ret);
    if ret_c != "void" {
        let _ = writeln!(out, "    {ret_c} ret_val;");
    }
    let _ = writeln!(out, "}} prpl_frame_{fname};\n");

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
        for (bit, expr) in defers.iter().enumerate() {
            let rendered = emit_expr_with_prefix(expr, "f->prpl_v_");
            let _ = writeln!(
                out,
                "                case {bit}: (void)({rendered}); break;"
            );
        }
        out.push_str("                default: break;\n");
        out.push_str("            }\n");
        out.push_str("        }\n");
        out.push_str("    }\n");
    }
    out.push_str("}\n\n");
}

#[derive(Default)]
struct Steps {
    fields: String,
    body: String,
    resumes: usize,
}

impl Steps {
    fn block(&mut self, stmts: &[PirStmt]) {
        for stmt in stmts {
            match stmt {
                PirStmt::Yield(expr) => {
                    self.resumes += 1;
                    let value = emit_expr_with_prefix(expr, "f->prpl_v_");
                    let state = self.resumes;
                    let _ = writeln!(
                        self.body,
                        "    if (yield_out) *yield_out = (int64_t)({value});"
                    );
                    let _ = writeln!(
                        self.body,
                        "    f->hdr.yielded = 1;\n    f->hdr.state = {state};\n    return true;\nprpl_resume_{state}: ;"
                    );
                }
                PirStmt::If {
                    cond,
                    then_body,
                    else_body,
                } => {
                    let test = emit_expr_with_prefix(cond, "f->prpl_v_");
                    let _ = writeln!(self.body, "    if ({test}) {{");
                    self.block(then_body);
                    self.body.push_str("    } else {\n");
                    self.block(else_body);
                    self.body.push_str("    }\n");
                }
                PirStmt::ForRange {
                    var,
                    start,
                    end,
                    inclusive: false,
                    body,
                } => {
                    let first = emit_expr_with_prefix(start, "f->prpl_v_");
                    let limit = emit_expr_with_prefix(end, "f->prpl_v_");
                    let _ = writeln!(self.fields, "    int64_t prpl_v_{var};");
                    let slot = format!("f->prpl_v_{var}");
                    let _ = writeln!(
                        self.body,
                        "    for ({slot} = {first}; {slot} < {limit}; ++{slot}) {{"
                    );
                    self.block(body);
                    self.body.push_str("    }\n");
                }
                PirStmt::Defer(_) => {}
                _ => unreachable!("only scalar frame statements reach this emitter"),
            }
        }
    }
}

fn emit_step_switch(out: &mut String, fname: &str, defers: usize, code: &Steps) {
    let _ = writeln!(
        out,
        "static bool prpl_step_{fname}(void *raw_frame, int64_t *yield_out) {{
    prpl_frame_{fname} *f = (prpl_frame_{fname} *)raw_frame;
    (void)yield_out;
    f->hdr.yielded = 0;
    if (f->hdr.done) return false;
    switch (f->hdr.state) {{
        case 0: break;"
    );
    for state in 1..=code.resumes {
        let _ = writeln!(out, "        case {state}: goto prpl_resume_{state};");
    }
    out.push_str("        default: return false;\n    }\n");
    for bit in 0..defers {
        let _ = writeln!(out, "    f->hdr.defer_mask |= (1ULL << {bit}U);");
    }
    out.push_str(&code.body);
    let _ = writeln!(
        out,
        "    prpl_unwind_{fname}(f);\n    f->hdr.done = 1;\n    return false;\n}}"
    );
}

fn emit_sync_wrapper(out: &mut String, func: &PirFn) {
    let fname = &func.name;
    let ret_c = c_type(&func.ret);
    let _ = writeln!(out, "{} {{", crate::emit_sync::fn_signature(func));
    let _ = writeln!(out, "    prpl_frame_{fname} frame;");
    out.push_str("    memset(&frame, 0, sizeof(frame));\n");
    for (pname, _) in &func.params {
        let _ = writeln!(out, "    frame.prpl_v_{pname} = prpl_v_{pname};");
    }
    let _ = writeln!(out, "    prpl_trampoline_run(&frame, prpl_step_{fname});");
    if ret_c != "void" {
        out.push_str("    return frame.ret_val;\n");
    }
    out.push_str("}\n\n");
}
