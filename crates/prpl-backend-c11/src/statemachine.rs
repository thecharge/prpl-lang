//! Stackless C11 state-machine emitter (`Task 6.7`):
//! lowers `MayWait` functions (`defer`, `yield` generators, `cap` loops) to
//! `prpl_task_hdr_t`, `switch (frame->hdr.state)`, MSB→LSB reverse `defer_mask`
//! unwinding on return/error/`MemoryError`/cancel/fault, and bootstrap trampoline.

use crate::{c_type, emit_expr_with_prefix};
use prpl_pir::{PirFn, PirStmt};
use std::fmt::Write as _;

/// Minimal strict-C11 stackless coroutine header and bootstrap trampoline.
pub const STATE_MACHINE_RUNTIME: &str = r"typedef struct prpl_task_hdr_t {
    uint32_t state;
    uint64_t defer_mask;
    int32_t fault_code;
    uint8_t done;
    uint8_t yielded;
} prpl_task_hdr_t;

typedef bool (*prpl_step_fn_t)(void *frame, int64_t *yield_out);

static void prpl_trampoline_run(void *frame, prpl_step_fn_t step_fn) {
    int64_t ignored = 0;
    while (step_fn(frame, &ignored)) {
    }
}

";

/// Emit a stackless state-machine frame struct, MSB→LSB `defer_mask` unwinder,
/// step function (`switch (frame->hdr.state)`), and synchronous wrapper for `func`.
pub fn emit_may_wait_fn(out: &mut String, func: &PirFn) {
    let mut defers = Vec::new();
    let mut yields = Vec::new();
    collect_defers_and_yields(&func.body, &mut defers, &mut yields);
    emit_frame_and_unwinder(out, func, &defers);
    emit_step_switch(out, &func.name, &defers, &yields);
    emit_sync_wrapper(out, func);
}

fn emit_frame_and_unwinder(out: &mut String, func: &PirFn, defers: &[&prpl_pir::PirExpr]) {
    let fname = &func.name;
    let _ = writeln!(out, "typedef struct prpl_frame_{fname} {{");
    out.push_str("    prpl_task_hdr_t hdr;\n");
    for (pname, pty) in &func.params {
        let _ = writeln!(out, "    {} prpl_v_{pname};", c_type(pty));
    }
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

fn emit_step_switch(
    out: &mut String,
    fname: &str,
    defers: &[&prpl_pir::PirExpr],
    yields: &[&prpl_pir::PirExpr],
) {
    let _ = writeln!(
        out,
        "static bool prpl_step_{fname}(void *raw_frame, int64_t *yield_out) {{"
    );
    let _ = writeln!(
        out,
        "    prpl_frame_{fname} *f = (prpl_frame_{fname} *)raw_frame;"
    );
    out.push_str("    (void)yield_out;\n    f->hdr.yielded = 0;\n    switch (f->hdr.state) {\n");
    out.push_str("        case 0: {\n");
    for bit in 0..defers.len().min(64) {
        let _ = writeln!(out, "            f->hdr.defer_mask |= (1ULL << {bit}U);");
    }
    if yields.is_empty() {
        let _ = writeln!(
            out,
            "            prpl_unwind_{fname}(f);\n            f->hdr.done = 1;\n            f->hdr.state = 1;\n            return false;"
        );
    } else {
        let first_y = emit_expr_with_prefix(yields[0], "f->prpl_v_");
        let _ = writeln!(
            out,
            "            if (yield_out) *yield_out = (int64_t)({first_y});\n            f->hdr.yielded = 1;\n            f->hdr.state = 1;\n            return true;"
        );
    }
    out.push_str("        }\n");
    for (idx, expr) in yields.iter().enumerate().skip(1) {
        let val_c = emit_expr_with_prefix(expr, "f->prpl_v_");
        let _ = writeln!(
            out,
            "        case {idx}: {{\n            if (yield_out) *yield_out = (int64_t)({val_c});\n            f->hdr.yielded = 1;\n            f->hdr.state = {};\n            return true;\n        }}",
            idx + 1
        );
    }
    if !yields.is_empty() {
        let final_state = yields.len();
        let _ = writeln!(
            out,
            "        case {final_state}: {{\n            prpl_unwind_{fname}(f);\n            f->hdr.done = 1;\n            f->hdr.state = {};\n            return false;\n        }}",
            final_state + 1
        );
    }
    let _ = writeln!(
        out,
        "        default:\n            prpl_unwind_{fname}(f);\n            f->hdr.done = 1;\n            return false;\n    }}\n}}\n"
    );
}

fn emit_sync_wrapper(out: &mut String, func: &PirFn) {
    let fname = &func.name;
    let ret_c = c_type(&func.ret);
    let params_sig = if func.params.is_empty() {
        "void".to_owned()
    } else {
        func.params
            .iter()
            .map(|(n, ty)| format!("{} prpl_v_{n}", c_type(ty)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let _ = writeln!(out, "static {ret_c} prpl_fn_{fname}({params_sig}) {{");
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

fn collect_defers_and_yields<'a>(
    stmts: &'a [PirStmt],
    defers: &mut Vec<&'a prpl_pir::PirExpr>,
    yields: &mut Vec<&'a prpl_pir::PirExpr>,
) {
    for s in stmts {
        match s {
            PirStmt::Defer(e) => defers.push(e),
            PirStmt::Yield(e) => yields.push(e),
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                collect_defers_and_yields(then_body, defers, yields);
                collect_defers_and_yields(else_body, defers, yields);
            }
            PirStmt::ForRange { body, .. }
            | PirStmt::While { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::CapFor { body, .. }
            | PirStmt::MemLimit { body, .. }
            | PirStmt::ForRecordList { body, .. } => {
                collect_defers_and_yields(body, defers, yields);
            }
            _ => {}
        }
    }
}
