//! Integer operations outside the signed 64-bit fast path (up to 512 bits).
#![allow(clippy::cast_possible_truncation)]
//! Keep the declared width independently of the payload. Most small results
//! still fit in the ordinary inline value. No shift uses an unchecked count.
use super::Control;
use super::words_u512::U512;
use crate::value::{Value, VmFault};
use prpl_diag::{code, native, runtime};
use prpl_syntax::ast::{BinOp, UnaryOp};
use prpl_syntax::bitwise::{BitOp, IntFormat, Width};
use std::cmp::Ordering;
use std::fmt;

/// The normalized pattern of a fixed-width PRPL integer (up to 512 bits).
/// Signed patterns extend through bit 511, allowing exact comparison across widths.
#[derive(Clone, Copy, Debug)]
pub struct Word {
    bits: U512,
    format: IntFormat,
}

impl fmt::Display for Word {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.bits.fmt_decimal(self.negative(), out)
    }
}

impl PartialEq for Word {
    fn eq(&self, other: &Self) -> bool {
        self.bits == other.bits && self.negative() == other.negative()
    }
}

impl Eq for Word {}

fn distance(format: IntFormat) -> u32 {
    u32::try_from(511 - format.width.limit()).expect("width is at most 512 bits")
}

impl Word {
    pub(crate) fn type_name(self) -> &'static str {
        use prpl_constants::types;
        match (self.format.width, self.format.signed) {
            (Width::Hex, true) => types::I512,
            (Width::Hex, false) => types::U512,
            (Width::Oct, true) => types::I256,
            (Width::Oct, false) => types::U256,
            (Width::Quad, true) => types::I128,
            (Width::Quad, false) => types::U128,
            (_, true) => types::I64,
            (_, false) => types::U64,
        }
    }

    fn new(bits: U512, format: IntFormat) -> Self {
        let n = distance(format);
        let bits = if format.signed {
            bits.shl(n).shr_arith(n)
        } else {
            bits.bitand(U512::MAX.shr_logical(n))
        };
        Self { bits, format }
    }

    fn negative(self) -> bool {
        self.format.signed && self.bits.is_neg_signed()
    }

    fn order(self, other: Self) -> Ordering {
        other
            .negative()
            .cmp(&self.negative())
            .then_with(|| self.bits.cmp_unsigned(other.bits))
    }

    fn value(self) -> Value {
        if self.negative() {
            if let Some(n) = self.bits.to_i64() {
                return Value::Int(n);
            }
        } else if let Some(n) = self.bits.to_u64() {
            return i64::try_from(n).map_or(Value::Unsigned(n), Value::Int);
        }
        Value::Wide(Box::new(self))
    }

    fn integer(value: &Value) -> Option<Self> {
        let (bits, signed) = match value {
            Value::Int(n) => (U512::from_i64(*n), true),
            Value::Unsigned(n) => (U512::from_u64(*n), false),
            Value::Wide(word) => return Some(**word),
            _ => return None,
        };
        Some(Self {
            bits,
            format: IntFormat {
                width: Width::Double,
                signed,
            },
        })
    }

    fn checked(self, format: IntFormat, line: usize) -> Result<Self, Control> {
        let result = Self::new(self.bits, format);
        if self == result {
            Ok(result)
        } else {
            Err(overflow(line))
        }
    }

    fn bitwise(self, op: BitOp, b: Self, line: usize) -> Result<Value, Control> {
        let bits = match op {
            BitOp::And => self.bits.bitand(b.bits),
            BitOp::Or => self.bits.bitor(b.bits),
            BitOp::Xor => self.bits.bitxor(b.bits),
            _ => {
                let op = self.format.operator(op);
                let lim = U512::from_u64(op.limit().cast_unsigned());
                if b.negative() || b.bits.cmp_unsigned(lim) == Ordering::Greater {
                    return Err(fault(line, op.count_message()));
                }
                let n = b.bits.0[0] as u32;
                match op {
                    BitOp::LimitedLeft(_) => self.bits.shl(n),
                    BitOp::LimitedRight(_) => self.bits.shr_arith(n),
                    _ => self
                        .bits
                        .bitand(U512::MAX.shr_logical(distance(self.format)))
                        .shr_logical(n),
                }
            }
        };
        Ok(Self::new(bits, self.format).value())
    }
}

fn fault(line: usize, msg: &'static str) -> Control {
    Control::Fault(VmFault::new(code::F002, line, msg))
}

fn overflow(line: usize) -> Control {
    fault(line, runtime::INTEGER_OVERFLOW)
}

/// Interpret a stored two's-complement literal at its declared width.
pub(crate) fn fits(value: &Value, format: IntFormat) -> bool {
    if let Value::Int(n) = value {
        return (*n >= 0 || format.signed) && format.normalize(*n) == *n;
    }
    Word::integer(value).is_some_and(|x| x == Word::new(x.bits, format))
}

/// Construct a fixed-width integer value from unsigned 512-bit limbs and sign.
pub(crate) fn from_wide(limbs: [u64; 8], negative: bool, format: IntFormat) -> Option<Value> {
    if !format.fits_wide(limbs, negative) {
        return None;
    }
    let raw = U512(limbs);
    let bits = if negative { raw.wrapping_neg() } else { raw };
    Some(Word::new(bits, format).value())
}

/// Evaluate a standalone wide integer literal (unsigned 512-bit or negated signed 512-bit).
pub(crate) fn wide_literal(limbs: [u64; 8], negative: bool, line: usize) -> Result<Value, Control> {
    let format = IntFormat {
        width: Width::Hex,
        signed: negative,
    };
    from_wide(limbs, negative, format).ok_or_else(|| overflow(line))
}

pub(super) fn unary(
    op: UnaryOp,
    format: IntFormat,
    value: &Value,
    line: usize,
) -> Result<Value, Control> {
    let a = Word::integer(value).ok_or_else(|| fault(line, native::EXPECTED_INT))?;
    if op == UnaryOp::Complement {
        Ok(Word::new(a.bits.bitnot(), format).value())
    } else {
        arithmetic(BinOp::Sub, Word::new(U512::ZERO, format), a, line)
    }
}

/// Both operands are integers, and at least one requires a larger payload.
pub(crate) fn wide_pair(a: &Value, b: &Value) -> bool {
    let integer = |v: &Value| matches!(v, Value::Int(_) | Value::Wide(_) | Value::Unsigned(_));
    !matches!((a, b), (Value::Int(_), Value::Int(_))) && integer(a) && integer(b)
}

pub(crate) fn binary(
    op: BinOp,
    format: Option<IntFormat>,
    left: &Value,
    right: &Value,
    line: usize,
) -> Result<Value, Control> {
    let value = |v| Word::integer(v).ok_or_else(|| fault(line, native::EXPECTED_INT));
    let a = value(left)?;
    let b = value(right)?;
    let format = format.unwrap_or(a.format);
    if let BinOp::Bit(bit) = op {
        return Word::new(a.bits, format).bitwise(bit, b, line);
    }
    if op.is_comparison() {
        let order = a.order(b);
        return Ok(Value::Bool(match op {
            BinOp::Eq => order.is_eq(),
            BinOp::Ne => order.is_ne(),
            BinOp::Ge => order.is_ge(),
            BinOp::Gt => order.is_gt(),
            BinOp::Le => order.is_le(),
            _ => order.is_lt(),
        }));
    }
    arithmetic(op, a.checked(format, line)?, b, line)
}

fn arithmetic(op: BinOp, a: Word, b: Word, line: usize) -> Result<Value, Control> {
    if matches!(op, BinOp::Rem | BinOp::Div) && b.bits.is_zero() {
        return Err(Control::Fault(VmFault::new(
            code::F004,
            line,
            native::DIVISION_BY_ZERO,
        )));
    }
    if op == BinOp::Pow && b.negative() {
        return Err(fault(line, runtime::NEGATIVE_EXPONENT));
    }
    let bits = if op == BinOp::Pow {
        let exp = if b.bits.cmp_unsigned(U512::from_u64(512)) == Ordering::Greater {
            512 + ((b.bits.0[0] as u32) & 1)
        } else {
            b.bits.0[0] as u32
        };
        a.bits.checked_pow(exp, a.format.signed)
    } else {
        let right = b.checked(a.format, line)?;
        calculate(op, a, right)
    };
    let value = Word {
        bits: bits.ok_or_else(|| overflow(line))?,
        format: a.format,
    };
    Ok(value.checked(a.format, line)?.value())
}

fn calculate(op: BinOp, a: Word, b: Word) -> Option<U512> {
    if a.format.signed {
        match op {
            BinOp::Add => a.bits.checked_add_signed(b.bits),
            BinOp::Sub => a.bits.checked_sub_signed(b.bits),
            BinOp::Mul => a.bits.checked_mul_signed(b.bits),
            BinOp::Div => a.bits.checked_div_signed(b.bits),
            BinOp::Rem => a.bits.rem_signed(b.bits),
            _ => None,
        }
    } else {
        match op {
            BinOp::Add => a.bits.checked_add_unsigned(b.bits),
            BinOp::Sub => a.bits.checked_sub_unsigned(b.bits),
            BinOp::Mul => a.bits.checked_mul_unsigned(b.bits),
            BinOp::Div => a.bits.div_rem_unsigned(b.bits).map(|(q, _)| q),
            BinOp::Rem => a.bits.div_rem_unsigned(b.bits).map(|(_, r)| r),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Word, binary, fits, unary, wide_pair};
    use crate::eval::words_u512::U512;
    use crate::value::Value;
    use prpl_syntax::ast::{BinOp, UnaryOp};
    use prpl_syntax::bitwise::{BitOp, IntFormat, Width};

    fn fmt(width: Width, signed: bool) -> IntFormat {
        IntFormat { width, signed }
    }

    #[test]
    fn word_type_names_cover_all_widths_and_signs() {
        let cases = [
            (Width::Hex, true, "i512"),
            (Width::Hex, false, "u512"),
            (Width::Oct, true, "i256"),
            (Width::Oct, false, "u256"),
            (Width::Quad, true, "i128"),
            (Width::Quad, false, "u128"),
            (Width::Double, true, "i64"),
            (Width::Double, false, "u64"),
        ];
        for (width, signed, expected) in cases {
            let w = Word::new(U512::from_u64(7), fmt(width, signed));
            assert_eq!(w.type_name(), expected);
        }
    }

    #[test]
    fn word_display_negative_and_inline_value_conversion() {
        let pos_i128 = Word::new(U512::from_i64(42), fmt(Width::Quad, true));
        assert!(!pos_i128.negative());
        assert_eq!(format!("{pos_i128}"), "42");
        assert_eq!(pos_i128.value(), Value::Int(42));

        let neg_i128 = Word::new(U512::from_i64(-42), fmt(Width::Quad, true));
        assert!(neg_i128.negative());
        assert_eq!(format!("{neg_i128}"), "-42");
        assert_eq!(neg_i128.value(), Value::Int(-42));

        let big_neg = Word::new(U512::from_i64(-1).shl(100), fmt(Width::Quad, true));
        assert!(big_neg.negative());
        assert!(matches!(big_neg.value(), Value::Wide(_)));

        let max_u512 = Word::new(U512::MAX, fmt(Width::Hex, false));
        assert!(!max_u512.negative());
        assert!(matches!(max_u512.value(), Value::Wide(_)));

        let u64_max_w = Word::new(U512::from_u64(u64::MAX), fmt(Width::Quad, false));
        assert_eq!(u64_max_w.value(), Value::Unsigned(u64::MAX));
    }

    #[test]
    fn bitwise_shifts_and_bounds_checks() {
        let u128_f = fmt(Width::Quad, false);
        let i128_f = fmt(Width::Quad, true);
        let bit = |op, f, a, b| binary(BinOp::Bit(op), Some(f), &Value::Int(a), &Value::Int(b), 1);

        assert_eq!(
            bit(BitOp::And, u128_f, 0xF0, 0x3C).unwrap(),
            Value::Int(0x30)
        );
        assert_eq!(
            bit(BitOp::Or, u128_f, 0xF0, 0x0F).unwrap(),
            Value::Int(0xFF)
        );
        assert_eq!(
            bit(BitOp::Xor, u128_f, 0xFF, 0x0F).unwrap(),
            Value::Int(0xF0)
        );
        assert_eq!(bit(BitOp::Shl, u128_f, 1, 4).unwrap(), Value::Int(16));
        assert!(bit(BitOp::Shl, u128_f, 1, 127).is_ok());
        assert!(bit(BitOp::Shl, u128_f, 1, 128).is_err());
        assert!(bit(BitOp::Shl, i128_f, 1, -1).is_err());
        assert_eq!(bit(BitOp::Shr, i128_f, -16, 2).unwrap(), Value::Int(-4));
        assert_eq!(bit(BitOp::Shr, u128_f, 16, 2).unwrap(), Value::Int(4));
    }

    #[test]
    fn signed_and_unsigned_arithmetic_ops() {
        let i128_f = fmt(Width::Quad, true);
        let u128_f = fmt(Width::Quad, false);

        assert_eq!(
            binary(
                BinOp::Add,
                Some(i128_f),
                &Value::Int(-10),
                &Value::Int(3),
                1
            )
            .unwrap(),
            Value::Int(-7)
        );
        assert_eq!(
            binary(BinOp::Sub, Some(i128_f), &Value::Int(3), &Value::Int(10), 1).unwrap(),
            Value::Int(-7)
        );
        assert_eq!(
            binary(BinOp::Mul, Some(i128_f), &Value::Int(-6), &Value::Int(7), 1).unwrap(),
            Value::Int(-42)
        );
        assert_eq!(
            binary(
                BinOp::Div,
                Some(i128_f),
                &Value::Int(-20),
                &Value::Int(6),
                1
            )
            .unwrap(),
            Value::Int(-3)
        );
        assert_eq!(
            binary(
                BinOp::Rem,
                Some(i128_f),
                &Value::Int(-20),
                &Value::Int(6),
                1
            )
            .unwrap(),
            Value::Int(-2)
        );
        assert_eq!(
            binary(BinOp::Add, Some(u128_f), &Value::Int(10), &Value::Int(0), 1).unwrap(),
            Value::Int(10)
        );
        assert_eq!(
            binary(BinOp::Sub, Some(u128_f), &Value::Int(10), &Value::Int(3), 1).unwrap(),
            Value::Int(7)
        );
        assert_eq!(
            binary(BinOp::Mul, Some(u128_f), &Value::Int(6), &Value::Int(7), 1).unwrap(),
            Value::Int(42)
        );
        assert_eq!(
            binary(BinOp::Div, Some(u128_f), &Value::Int(20), &Value::Int(6), 1).unwrap(),
            Value::Int(3)
        );
        assert_eq!(
            binary(BinOp::Rem, Some(u128_f), &Value::Int(20), &Value::Int(6), 1).unwrap(),
            Value::Int(2)
        );
    }

    #[test]
    fn div_zero_and_pow_clamping_faults() {
        let i128_f = fmt(Width::Quad, true);
        let u128_f = fmt(Width::Quad, false);
        let u512_f = fmt(Width::Hex, false);

        assert!(binary(BinOp::Div, Some(i128_f), &Value::Int(5), &Value::Int(0), 1).is_err());
        assert!(binary(BinOp::Rem, Some(u128_f), &Value::Int(5), &Value::Int(0), 1).is_err());
        assert!(binary(BinOp::Pow, Some(i128_f), &Value::Int(2), &Value::Int(-1), 1).is_err());

        assert_eq!(
            binary(BinOp::Pow, Some(u128_f), &Value::Int(2), &Value::Int(3), 1).unwrap(),
            Value::Int(8)
        );
        assert_eq!(
            binary(
                BinOp::Pow,
                Some(i128_f),
                &Value::Int(-1),
                &Value::Int(513),
                1
            )
            .unwrap(),
            Value::Int(-1)
        );
        assert_eq!(
            binary(
                BinOp::Pow,
                Some(i128_f),
                &Value::Int(-1),
                &Value::Int(514),
                1
            )
            .unwrap(),
            Value::Int(1)
        );
        assert!(
            binary(
                BinOp::Pow,
                Some(u512_f),
                &Value::Int(2),
                &Value::Int(513),
                1
            )
            .is_err()
        );
        assert!(
            binary(
                BinOp::Pow,
                Some(u512_f),
                &Value::Int(2),
                &Value::Unsigned(1u64 << 32),
                1
            )
            .is_err()
        );
    }

    #[test]
    fn unary_comparisons_fits_and_wide_pair() {
        let i128_f = fmt(Width::Quad, true);
        let u128_f = fmt(Width::Quad, false);

        assert_eq!(
            unary(UnaryOp::Neg, i128_f, &Value::Int(9), 1).unwrap(),
            Value::Int(-9)
        );
        assert_eq!(
            unary(UnaryOp::Complement, i128_f, &Value::Int(0), 1).unwrap(),
            Value::Int(-1)
        );
        assert!(fits(&Value::Int(10), u128_f));
        assert!(!fits(&Value::Int(-1), u128_f));
        assert!(wide_pair(&Value::Unsigned(1), &Value::Int(2)));
        assert!(!wide_pair(&Value::Int(1), &Value::Int(2)));

        assert_eq!(
            binary(BinOp::Lt, None, &Value::Int(-5), &Value::Unsigned(1), 1).unwrap(),
            Value::Bool(true)
        );
        assert_eq!(
            binary(
                BinOp::Gt,
                None,
                &Value::Unsigned(u64::MAX),
                &Value::Int(1),
                1
            )
            .unwrap(),
            Value::Bool(true)
        );
        assert_eq!(
            binary(BinOp::Eq, None, &Value::Unsigned(7), &Value::Int(7), 1).unwrap(),
            Value::Bool(true)
        );
    }
}
