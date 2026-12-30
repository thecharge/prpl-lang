//! Route sized integer operations through the same helpers on hosted,
//! WebAssembly and embedded targets. Resolve pointer width in the C target.
use super::ValEmitter;
use prpl_pir::{PirExpr, PirWord};
use prpl_syntax::ast::{BinOp, UnaryOp};
use prpl_syntax::bitwise::{BitOp, IntFormat, Width};

pub(super) fn width_code(format: IntFormat) -> String {
    if format.width == Width::Pointer {
        "(unsigned)(8 * sizeof(void *))".to_owned()
    } else {
        (format.width.limit() + 1).to_string()
    }
}

fn is_zero_const(expr: &PirExpr) -> bool {
    matches!(
        expr,
        PirExpr::Int(0)
            | PirExpr::Word {
                operation: PirWord::Magnitude(0),
                ..
            }
    )
}

fn is_one_const(expr: &PirExpr) -> bool {
    matches!(
        expr,
        PirExpr::Int(1)
            | PirExpr::Word {
                operation: PirWord::Magnitude(1),
                ..
            }
    )
}

impl ValEmitter<'_> {
    fn emit_word_shl_mask_check(
        &mut self,
        out: &mut String,
        pad: &str,
        invert: &str,
        format: IntFormat,
        a: &PirExpr,
        b: &PirExpr,
    ) -> Option<String> {
        let width = width_code(format);
        let signed = format.signed;
        if let PirExpr::Word {
            format: inner_fmt,
            operation: PirWord::Binary(BinOp::Bit(BitOp::Shl | BitOp::LimitedLeft(_)), base, shift),
            line: shift_line,
        } = b
            && *inner_fmt == format
        {
            let mv = self.emit_first(
                out,
                pad,
                a,
                &[base.as_ref().clone(), shift.as_ref().clone()],
            );
            let bv = self.emit_first(out, pad, base, std::slice::from_ref(shift));
            let sv = self.emit_expr(out, shift, pad);
            return Some(format!(
                "pv_bool({invert}pv_word_and_shl_nonzero({mv}, {bv}, {sv}, {width}, {signed}, {shift_line}))"
            ));
        }
        if let PirExpr::Word {
            format: inner_fmt,
            operation: PirWord::Binary(BinOp::Bit(BitOp::Shl | BitOp::LimitedLeft(_)), base, shift),
            line: shift_line,
        } = a
            && *inner_fmt == format
        {
            let bv = self.emit_first(out, pad, base, &[shift.as_ref().clone(), b.clone()]);
            let sv = self.emit_first(out, pad, shift, std::slice::from_ref(b));
            let mv = self.emit_expr(out, b, pad);
            return Some(format!(
                "pv_bool({invert}pv_word_and_shl_nonzero({mv}, {bv}, {sv}, {width}, {signed}, {shift_line}))"
            ));
        }
        None
    }

    pub(super) fn emit_word_mask_check(
        &mut self,
        out: &mut String,
        pad: &str,
        op: BinOp,
        left: &PirExpr,
        right: &PirExpr,
    ) -> Option<String> {
        let invert = match op {
            BinOp::Ne => "",
            BinOp::Eq => "!",
            _ => return None,
        };
        let candidate = if is_zero_const(right) {
            left
        } else if is_zero_const(left) {
            right
        } else {
            return None;
        };
        let PirExpr::Word {
            format,
            operation: PirWord::Binary(BinOp::Bit(BitOp::And), a, b),
            line,
        } = candidate
        else {
            return None;
        };
        let width = width_code(*format);
        let signed = format.signed;
        if let PirExpr::Word {
            format: inner_fmt,
            operation:
                PirWord::Binary(
                    BinOp::Bit(
                        BitOp::Shr
                        | BitOp::Ushr
                        | BitOp::LimitedRight(_)
                        | BitOp::LimitedLogical(_),
                    ),
                    mask,
                    shift,
                ),
            line: shift_line,
        } = a.as_ref()
            && *inner_fmt == *format
            && is_one_const(b)
        {
            let mv = self.emit_first(out, pad, mask, std::slice::from_ref(shift));
            let sv = self.emit_expr(out, shift, pad);
            return Some(format!(
                "pv_bool({invert}pv_word_test_bit({mv}, {sv}, {width}, {signed}, {shift_line}))"
            ));
        }
        if let Some(shl) = self.emit_word_shl_mask_check(out, pad, invert, *format, a, b) {
            return Some(shl);
        }
        let av = self.emit_first(out, pad, a, std::slice::from_ref(b));
        let bv = self.emit_expr(out, b, pad);
        Some(format!(
            "pv_bool({invert}pv_word_and_nonzero({av}, {bv}, {width}, {signed}, {line}))"
        ))
    }
    pub(crate) fn sized_cast(value: &str, ty: &str, member: bool) -> Option<String> {
        let format = IntFormat::named(ty)?;
        let width = width_code(format);
        let signed = format.signed;
        Some(format!("pv_as_word({value}, {width}, {signed}, {member})"))
    }

    pub(super) fn emit_word(
        &mut self,
        out: &mut String,
        pad: &str,
        format: IntFormat,
        operation: &PirWord,
        line: usize,
    ) -> String {
        let width = width_code(format);
        let signed = format.signed;
        match operation {
            PirWord::Magnitude(n) => {
                format!(
                    "pv_word_bind(pv_word_value(word_from_u64(UINT64_C({n}), false)), {width}, {signed}, {line})"
                )
            }
            PirWord::Wide(limbs, negative) => {
                format!(
                    "pv_word_wide_literal(UINT64_C({}), UINT64_C({}), UINT64_C({}), UINT64_C({}), UINT64_C({}), UINT64_C({}), UINT64_C({}), UINT64_C({}), {negative}, {width}, {signed}, {line})",
                    limbs[0], limbs[1], limbs[2], limbs[3], limbs[4], limbs[5], limbs[6], limbs[7],
                )
            }
            PirWord::Bind(value) => {
                let v = self.emit_expr(out, value, pad);
                format!("pv_word_bind({v}, {width}, {signed}, {line})")
            }
            PirWord::Unary(op, value) => {
                let v = self.emit_expr(out, value, pad);
                let invert = *op == UnaryOp::Complement;
                format!("pv_word_unary({v}, {width}, {signed}, {invert}, {line})")
            }
            PirWord::Binary(op, left, right) => {
                if let Some(fast) = self.emit_word_mask_check(out, pad, *op, left, right) {
                    return fast;
                }
                let a = self.emit_first(out, pad, left, std::slice::from_ref(right));
                let b = self.emit_expr(out, right, pad);
                let kind = match op {
                    BinOp::Bit(bit) => {
                        let name = crate::emit_sync::bit_symbol(*bit);
                        return format!(
                            "pv_word_bits({a}, {b}, {width}, {signed}, {name}, {line})"
                        );
                    }
                    BinOp::Add => "PRPL_WORD_ADD",
                    BinOp::Sub => "PRPL_WORD_SUB",
                    BinOp::Mul => "PRPL_WORD_MUL",
                    BinOp::Div => "PRPL_WORD_DIV",
                    BinOp::Rem => "PRPL_WORD_REM",
                    BinOp::Pow => "PRPL_WORD_POW",
                    _ => return Self::eager_operator(*op, &a, &b, line),
                };
                format!("pv_word_math({a}, {b}, {width}, {signed}, {kind}, {line})")
            }
        }
    }
}

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
