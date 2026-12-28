//! Integer literal notation shared by lexical scanning and numeric conversion.

/// A radix with an explicit PRPL literal prefix.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Prefix {
    /// Binary digits.
    Binary,
    /// Hexadecimal digits.
    Hex,
}

impl Prefix {
    /// Recognize a literal prefix without consuming input.
    pub fn read(source: &[u8]) -> Option<Self> {
        match source {
            [b'0', b'b' | b'B', ..] => Some(Self::Binary),
            [b'0', b'x' | b'X', ..] => Some(Self::Hex),
            _ => None,
        }
    }

    /// Return the radix used by the integer converter.
    pub const fn radix(self) -> u32 {
        match self {
            Self::Binary => 2,
            Self::Hex => 16,
        }
    }

    /// Accept a digit or a PRPL digit separator during lexical scanning.
    pub fn accepts(self, byte: u8) -> bool {
        byte == b'_'
            || match self {
                Self::Binary => matches!(byte, b'0' | b'1'),
                Self::Hex => byte.is_ascii_hexdigit(),
            }
    }
}

/// Interpret an expression literal. Prefixed literals represent unsigned bit patterns.
pub fn expression(source: &str) -> Option<i64> {
    let clean = source.replace('_', "");
    match Prefix::read(clean.as_bytes()) {
        Some(prefix) => u64::from_str_radix(&clean[2..], prefix.radix())
            .ok()
            .map(u64::cast_signed),
        None => clean.parse().ok(),
    }
}

/// Apply an endpoint sign before checking the signed 64-bit range.
pub fn endpoint(source: &str, negative: bool) -> Option<i64> {
    let clean = source.replace('_', "");
    let magnitude = match Prefix::read(clean.as_bytes()) {
        Some(prefix) => i128::from_str_radix(&clean[2..], prefix.radix()).ok()?,
        None => clean.parse::<i128>().ok()?,
    };
    i64::try_from(if negative {
        magnitude.checked_neg()?
    } else {
        magnitude
    })
    .ok()
}

/// Parse an unsigned 512-bit decimal, `0x` hex, or `0b` binary literal into little-endian `[u64; 8]`.
/// Returns `None` on invalid digits or overflow (`>= 2^512`).
pub fn wide_literal(source: &str) -> Option<[u64; 8]> {
    let clean = source.replace('_', "");
    let (radix, digits) = match Prefix::read(clean.as_bytes()) {
        Some(prefix) => (u64::from(prefix.radix()), &clean[2..]),
        None => (10u64, clean.as_str()),
    };
    if digits.is_empty() {
        return None;
    }
    let mut limbs = [0u64; 8];
    for ch in digits.chars() {
        let digit = u64::from(ch.to_digit(u32::try_from(radix).ok()?)?);
        let mut carry = u128::from(digit);
        for limb in &mut limbs {
            let acc = u128::from(*limb) * u128::from(radix) + carry;
            *limb = u64::try_from(acc & u128::from(u64::MAX)).unwrap_or(0);
            carry = acc >> 64;
        }
        if carry != 0 {
            return None;
        }
    }
    Some(limbs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notation_and_signed_endpoints_follow_the_language_contract() {
        for raw in ["42", "0b10_1010", "0B101010", "0x2a", "0X2A"] {
            assert_eq!(expression(raw), Some(42));
            assert_eq!(endpoint(raw, true), Some(-42));
        }
        assert_eq!(expression("0xffff_ffff_ffff_ffff"), Some(-1));
        assert_eq!(endpoint("0X8000000000000000", true), Some(i64::MIN));
        assert_eq!(endpoint("0x7fffffffffffffff", false), Some(i64::MAX));
        assert_eq!(endpoint("0X8000000000000000", false), None);
        assert_eq!(endpoint("0X8000000000000001", true), None);
        for invalid in ["", "0x", "0b2", "0O77", "0x10000000000000000"] {
            assert_eq!(expression(invalid), None);
        }
    }

    #[test]
    fn wide_literal_parses_decimal_hex_binary_and_rejects_overflow() {
        assert_eq!(wide_literal("42"), Some([42, 0, 0, 0, 0, 0, 0, 0]));
        assert_eq!(
            wide_literal("0x1_0000_0000_0000_0000"),
            Some([0, 1, 0, 0, 0, 0, 0, 0])
        );
        assert_eq!(
            wide_literal("0b1010_0101"),
            Some([0xa5, 0, 0, 0, 0, 0, 0, 0])
        );
        let max_hex = format!("0x{}", "f".repeat(128));
        assert_eq!(wide_literal(&max_hex), Some([u64::MAX; 8]));
        let ovf_hex = format!("0x1{}", "0".repeat(128));
        assert_eq!(wide_literal(&ovf_hex), None);
        assert_eq!(wide_literal(""), None);
        assert_eq!(wide_literal("0x"), None);
        assert_eq!(wide_literal("0xzz"), None);
    }
}

#[test]
fn scanner_accepts_exactly_the_radix_digits_and_separator() {
    for byte in u8::MIN..=u8::MAX {
        assert_eq!(
            Prefix::Binary.accepts(byte),
            b"01_".contains(&byte),
            "{byte}"
        );
        assert_eq!(
            Prefix::Hex.accepts(byte),
            b"0123456789abcdefABCDEF_".contains(&byte),
            "{byte}"
        );
    }
}
