//! Checked unsigned operations on the solver's native 64-bit bit vectors.
//! Wider and target-dependent words stay unknown until a sort exists for them.

use super::{SmtCtx, SymVal, bv_comparison, eval_binary_vals, eval_expr, eval_unary, unsupported};
use crate::smtlib::{SmtSort, bv64_lit};
use prpl_pir::PirWord;
use prpl_syntax::ast::{BinOp, UnaryOp};
use prpl_syntax::bitwise::{IntFormat, Width};
use std::collections::BTreeMap;

pub(super) fn evaluate(
    ctx: &mut SmtCtx<'_>,
    format: IntFormat,
    operation: &PirWord,
    env: &BTreeMap<String, SymVal>,
    pc: &str,
) -> SymVal {
    if format.width != Width::Double || format.signed {
        return unsupported(ctx);
    }
    match operation {
        PirWord::Bind(value) => {
            let item = eval_expr(ctx, value, env, pc);
            unsigned(ctx, item, pc)
        }
        PirWord::Magnitude(n) => SymVal::Bv64 {
            term: bv64_lit(n.cast_signed()),
            signed: false,
            const_val: Some(n.cast_signed()),
        },
        PirWord::Wide(limbs, false) if limbs[1..].iter().all(|&w| w == 0) => SymVal::Bv64 {
            term: bv64_lit(limbs[0].cast_signed()),
            signed: false,
            const_val: Some(limbs[0].cast_signed()),
        },
        PirWord::Unary(UnaryOp::Complement, arg) => {
            let result = eval_unary(ctx, UnaryOp::Complement, arg, env, pc);
            let SymVal::Bv64 {
                term, const_val, ..
            } = result
            else {
                return unsupported(ctx);
            };
            SymVal::Bv64 {
                term,
                signed: false,
                const_val,
            }
        }
        PirWord::Wide(_, _) | PirWord::Unary(_, _) => unsupported(ctx),
        PirWord::Binary(op, a, b) => {
            let left = eval_expr(ctx, a, env, pc);
            let right = eval_expr(ctx, b, env, pc);
            if op.is_comparison() {
                return eval_binary_vals(ctx, *op, &left, &right, pc);
            }
            let left = unsigned(ctx, left, pc);
            if let BinOp::Bit(bit) = op {
                return eval_binary_vals(ctx, BinOp::Bit(format.operator(*bit)), &left, &right, pc);
            }
            let right = unsigned(ctx, right, pc);
            checked(ctx, *op, &left, &right, pc)
        }
    }
}

pub(super) fn unsigned(ctx: &mut SmtCtx<'_>, v: SymVal, pc: &str) -> SymVal {
    let SymVal::Bv64 {
        term,
        const_val,
        signed,
    } = v
    else {
        return unsupported(ctx);
    };
    if signed && const_val.is_none_or(|n| n < 0) {
        ctx.push_overflow(pc, &format!("(bvslt {term} (_ bv0 64))"));
    }
    SymVal::Bv64 {
        term,
        const_val,
        signed: false,
    }
}

fn checked(ctx: &mut SmtCtx<'_>, op: BinOp, a: &SymVal, b: &SymVal, pc: &str) -> SymVal {
    let (SymVal::Bv64 { term: l, .. }, SymVal::Bv64 { term: r, .. }) = (a, b) else {
        return unsupported(ctx);
    };
    let invalid = match op {
        BinOp::Add => format!("(bvult (bvadd {l} {r}) {l})"),
        BinOp::Sub => format!("(bvult {l} {r})"),
        BinOp::Mul => format!(
            "(not (= ((_ extract 127 64) (bvmul ((_ zero_extend 64) {l}) ((_ zero_extend 64) {r}))) (_ bv0 64)))"
        ),
        BinOp::Rem => format!("(= {r} (_ bv0 64))"),
        _ => return unsupported(ctx),
    };
    ctx.push_overflow(pc, &invalid);
    eval_binary_vals(ctx, op, a, b, pc)
}

/// Comparing a signed and an unsigned value requires one more bit. Neither
/// reinterpreting a negative operand nor truncating the unsigned one is sound.
pub(super) fn mixed_comparison(
    ctx: &mut SmtCtx<'_>,
    op: BinOp,
    a: &SymVal,
    b: &SymVal,
) -> Option<SymVal> {
    let (
        SymVal::Bv64 {
            term: l,
            signed: ls,
            ..
        },
        SymVal::Bv64 {
            term: r,
            signed: rs,
            ..
        },
    ) = (a, b)
    else {
        return None;
    };
    if ls == rs {
        return None;
    }
    let extend = |sign: bool| if sign { "sign_extend" } else { "zero_extend" };
    let cmp = match op {
        BinOp::Eq => "=",
        BinOp::Ne => "distinct",
        _ => bv_comparison(op, true),
    };
    let condition = format!(
        "({cmp} ((_ {} 1) {l}) ((_ {} 1) {r}))",
        extend(*ls),
        extend(*rs)
    );
    Some(SymVal::Bool(ctx.def_tmp(SmtSort::Bool, &condition)))
}
