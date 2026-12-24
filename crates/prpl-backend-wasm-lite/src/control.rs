//! Emit control flow for loops, conditional output and checked remainder.
use super::{
    CompileCtx, IMP_PRINT_I64, IMP_PRINT_NL, IMP_PRINT_STR, emit_consume_fuel, emit_expr_i32_bool,
    emit_expr_i64, emit_stmts,
};
use prpl_check::Ty;
use prpl_pir::{PirExpr, PirPrintPart, PirStmt};

fn begin_loop(ctx: &mut CompileCtx<'_>) {
    ctx.body.block_void();
    ctx.body.loop_void();
    // Only intervening conditionals contribute to a jump to the nearest loop.
    ctx.loop_depths.push(ctx.block_depth);
    ctx.push_scope();
    emit_consume_fuel(ctx);
}

fn finish_loop(ctx: &mut CompileCtx<'_>) {
    ctx.body.br(0);
    ctx.pop_scope();
    ctx.loop_depths.pop();
    ctx.body.end();
    ctx.body.end();
}

pub(super) fn emit_loop(
    ctx: &mut CompileCtx<'_>,
    cond: Option<&PirExpr>,
    body: &[PirStmt],
) -> Result<(), String> {
    begin_loop(ctx);
    if let Some(cond) = cond {
        emit_expr_i32_bool(ctx, cond)?;
        ctx.body.op(0x45); // i32.eqz
        ctx.body.br_if(1);
    }
    emit_stmts(ctx, body)?;
    finish_loop(ctx);
    Ok(())
}

pub(super) fn emit_for_range(
    ctx: &mut CompileCtx<'_>,
    var: &str,
    start: &PirExpr,
    end: &PirExpr,
    inclusive: bool,
    body: &[PirStmt],
) -> Result<(), String> {
    // Resolve both bounds before the induction variable hides any outer binding.
    let cursor = ctx.alloc_temp();
    let limit = ctx.alloc_temp();
    emit_expr_i64(ctx, start)?;
    ctx.body.local_set(cursor);
    emit_expr_i64(ctx, end)?;
    ctx.body.local_set(limit);
    begin_loop(ctx);
    ctx.body.local_get(cursor);
    ctx.body.local_get(limit);
    ctx.body.op(if inclusive { 0x55 } else { 0x59 }); // i64.gt_s / i64.ge_s
    ctx.body.br_if(1);
    let current = ctx.declare_local(var);
    ctx.body.local_get(cursor);
    ctx.body.local_set(current);
    // Advance before the body, so skip cannot repeat the current iteration.
    if inclusive {
        ctx.body.local_get(cursor);
        ctx.body.local_get(limit);
        ctx.body.op(0x51); // i64.eq
        ctx.body.if_void();
        // Mark the closed range empty without incrementing its final item.
        ctx.body.i64_const(1);
        ctx.body.local_set(cursor);
        ctx.body.i64_const(0);
        ctx.body.local_set(limit);
        ctx.body.else_op();
    }
    ctx.body.local_get(cursor);
    ctx.body.i64_const(1);
    ctx.body.op(0x7C); // i64.add
    ctx.body.local_set(cursor);
    if inclusive {
        ctx.body.end();
    }
    emit_stmts(ctx, body)?;
    finish_loop(ctx);
    Ok(())
}

fn print_text(ctx: &mut CompileCtx<'_>, s: &str) {
    let (off, len) = ctx.pool.intern(s);
    ctx.body.i32_const(off);
    ctx.body.i32_const(len);
    ctx.body.call(IMP_PRINT_STR);
}

pub(super) fn emit_print(ctx: &mut CompileCtx<'_>, parts: &[PirPrintPart]) -> Result<(), String> {
    for part in parts {
        match part {
            PirPrintPart::Lit(s) => print_text(ctx, s),
            PirPrintPart::Expr(expr, Ty::Bool) => {
                emit_expr_i32_bool(ctx, expr)?;
                ctx.body.if_void();
                print_text(ctx, "true");
                ctx.body.else_op();
                print_text(ctx, "false");
                ctx.body.end();
            }
            PirPrintPart::Expr(expr, Ty::Int) => {
                emit_expr_i64(ctx, expr)?;
                ctx.body.call(IMP_PRINT_I64);
            }
            PirPrintPart::Expr(_, ty) => {
                return Err(format!(prpl_diag::error_text!(wasm_print_type), ty));
            }
        }
    }
    ctx.body.call(IMP_PRINT_NL);
    Ok(())
}

// The operands are already on the stack. WASM returns zero for MIN % -1,
// while PRPL requires the same overflow trap as MIN / -1.
pub(super) fn emit_remainder(ctx: &mut CompileCtx<'_>) {
    let right = ctx.alloc_temp();
    let left = ctx.alloc_temp();
    ctx.body.local_set(right);
    ctx.body.local_set(left);
    for (local, value) in [(left, i64::MIN), (right, -1)] {
        ctx.body.local_get(local);
        ctx.body.i64_const(value);
        ctx.body.op(0x51); // i64.eq
    }
    ctx.body.op(0x71); // i32.and
    ctx.body.if_void();
    ctx.body.unreachable();
    ctx.body.end();
    ctx.body.local_get(left);
    ctx.body.local_get(right);
    ctx.body.op(0x81); // i64.rem_s
}
