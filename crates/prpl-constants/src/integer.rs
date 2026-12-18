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
