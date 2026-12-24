//! Integer operations outside the signed 64-bit fast path.
//! Keep the declared width independently of the payload. Most small results
//! still fit in the ordinary inline value. No shift uses an unchecked count.
use super::Control;
use crate::value::{Value, VmFault};
use ethnum::{I256, U256};
use prpl_diag::{code, native, runtime};
use prpl_syntax::ast::{BinOp, UnaryOp};
use prpl_syntax::bitwise::{BitOp, IntFormat, Width};
use std::cmp::Ordering;
use std::fmt;

/// The normalized pattern of a fixed-width PRPL integer. Signed patterns
/// extend through bit 255, allowing exact comparison across integer widths.
#[derive(Clone, Copy, Debug)]
pub struct Word {
    bits: U256,
    format: IntFormat,
}

impl fmt::Display for Word {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.negative() {
            self.bits.as_i256().fmt(out)
        } else {
            self.bits.fmt(out)
        }
    }
}

impl PartialEq for Word {
    fn eq(&self, other: &Self) -> bool {
        self.bits == other.bits && self.negative() == other.negative()
    }
}

impl Eq for Word {}

fn distance(format: IntFormat) -> u32 {
    u32::try_from(255 - format.width.limit()).expect("width is at most 256 bits")
}

impl Word {
    pub(crate) fn type_name(self) -> &'static str {
        use prpl_constants::types;
        match (self.format.width, self.format.signed) {
            (Width::Oct, true) => types::I256,
            (Width::Oct, false) => types::U256,
            (Width::Quad, true) => types::I128,
            (Width::Quad, false) => types::U128,
            (_, true) => types::I64,
            (_, false) => types::U64,
        }
    }

    fn new(bits: U256, format: IntFormat) -> Self {
        let n = distance(format);
        let bits = if format.signed {
            ((bits << n).as_i256() >> n).as_u256()
        } else {
            bits & (U256::MAX >> n)
        };
        Self { bits, format }
    }

    fn negative(self) -> bool {
        self.format.signed && self.bits.as_i256() < I256::ZERO
    }

    fn order(self, other: Self) -> Ordering {
        other
            .negative()
            .cmp(&self.negative())
            .then_with(|| self.bits.cmp(&other.bits))
    }

    fn value(self) -> Value {
        if self.negative() {
            if let Ok(n) = i64::try_from(self.bits.as_i256()) {
                return Value::Int(n);
            }
        } else if let Ok(n) = u64::try_from(self.bits) {
            return i64::try_from(n).map_or(Value::Unsigned(n), Value::Int);
        }
        Value::Wide(Box::new(self))
    }

    fn integer(value: &Value) -> Option<Self> {
        let (bits, signed) = match value {
            Value::Int(n) => (I256::from(*n).as_u256(), true),
            Value::Unsigned(n) => (U256::from(*n), false),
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
            BitOp::And => self.bits & b.bits,
            BitOp::Or => self.bits | b.bits,
            BitOp::Xor => self.bits ^ b.bits,
            _ => {
                let op = self.format.operator(op);
                if b.negative() || b.bits > U256::from(op.limit().cast_unsigned()) {
                    return Err(fault(line, op.count_message()));
                }
                let n = b.bits.as_u32();
                match op {
                    BitOp::LimitedLeft(_) => self.bits << n,
                    BitOp::LimitedRight(_) => (self.bits.as_i256() >> n).as_u256(),
                    _ => (self.bits & (U256::MAX >> distance(self.format))) >> n,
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
/// Test mathematical membership without discarding any upper limbs.
pub(crate) fn fits(value: &Value, format: IntFormat) -> bool {
    if let Value::Int(n) = value {
        return (*n >= 0 || format.signed) && format.normalize(*n) == *n;
    }
    Word::integer(value).is_some_and(|x| x == Word::new(x.bits, format))
}

pub(super) fn unary(
    op: UnaryOp,
    format: IntFormat,
    value: &Value,
    line: usize,
) -> Result<Value, Control> {
    let a = Word::integer(value).ok_or_else(|| fault(line, native::EXPECTED_INT))?;
    if op == UnaryOp::Complement {
        Ok(Word::new(!a.bits, format).value())
    } else {
        arithmetic(BinOp::Sub, Word::new(U256::ZERO, format), a, line)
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
    if matches!(op, BinOp::Rem | BinOp::Div) && b.bits == U256::ZERO {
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
        // Values other than zero, one and minus one overflow by exponent
        // 256. Preserve parity for minus one even for very large exponents.
        let exp = if b.bits > U256::from(256u32) {
            256 + (b.bits.as_u32() & 1)
        } else {
            b.bits.as_u32()
        };
        if a.format.signed {
            a.bits.as_i256().checked_pow(exp).map(I256::as_u256)
        } else {
            a.bits.checked_pow(exp)
        }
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

fn calculate(op: BinOp, a: Word, b: Word) -> Option<U256> {
    if a.format.signed {
        let (a, b) = (a.bits.as_i256(), b.bits.as_i256());
        match op {
            BinOp::Add => a.checked_add(b),
            BinOp::Sub => a.checked_sub(b),
            BinOp::Mul => a.checked_mul(b),
            BinOp::Div => a.checked_div(b),
            BinOp::Rem => Some(a.wrapping_rem(b)),
            _ => None,
        }
        .map(I256::as_u256)
    } else {
        match op {
            BinOp::Add => a.bits.checked_add(b.bits),
            BinOp::Sub => a.bits.checked_sub(b.bits),
            BinOp::Mul => a.bits.checked_mul(b.bits),
            BinOp::Div => a.bits.checked_div(b.bits),
            BinOp::Rem => a.bits.checked_rem(b.bits),
            _ => None,
        }
    }
}
