//! Route sized integer operations through the same helpers on hosted,
//! WebAssembly and embedded targets. Resolve pointer width in the C target.
use super::ValEmitter;
use prpl_pir::PirWord;
use prpl_syntax::ast::{BinOp, UnaryOp};
use prpl_syntax::bitwise::{IntFormat, Width};

pub(super) fn width_code(format: IntFormat) -> String {
    if format.width == Width::Pointer {
        "(unsigned)(8 * sizeof(void *))".to_owned()
    } else {
        (format.width.limit() + 1).to_string()
    }
}

impl ValEmitter<'_> {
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
