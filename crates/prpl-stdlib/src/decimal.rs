//! Exact base-10 fixed-point `Decimal` arithmetic (`std/decimal`) using 128-bit scaled integers
//! with automatic arbitrary-precision `BigDecimal` fallback when operands exceed 38 digits.

#[path = "decimal_big.rs"]
mod big;

const MAX_SCALE: u8 = 28;

/// Exact base-10 decimal value: `mantissa * 10^(-scale)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decimal {
    /// Signed 128-bit scaled integer.
    pub mantissa: i128,
    /// Number of fractional decimal digits (`0..=28`).
    pub scale: u8,
}

fn pow10(exp: u8) -> Option<i128> {
    10_i128.checked_pow(u32::from(exp))
}

fn parse_dec_body(bytes: &[u8]) -> Result<(i128, u8), &'static str> {
    let err = prpl_diag::native::INVALID_DECIMAL;
    let mut acc: i128 = 0;
    let mut scale: u8 = 0;
    let mut seen_dot = false;
    let mut seen_digit = false;
    for &b in bytes {
        if b == b'.' && !seen_dot {
            seen_dot = true;
            continue;
        }
        if !b.is_ascii_digit() {
            return Err(err);
        }
        seen_digit = true;
        if seen_dot {
            scale = scale.checked_add(1).ok_or(err)?;
            if scale > MAX_SCALE {
                return Err(err);
            }
        }
        acc = acc
            .checked_mul(10)
            .and_then(|v| v.checked_add(i128::from(b - b'0')))
            .ok_or(err)?;
    }
    if !seen_digit {
        return Err(err);
    }
    Ok((acc, scale))
}

/// Parse an exact base-10 decimal string (e.g. `"-19.99"`, `"0.10"`, `"42"`).
pub fn parse(raw: &str) -> Result<Decimal, &'static str> {
    let err = prpl_diag::native::INVALID_DECIMAL;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(err);
    }
    let bytes = trimmed.as_bytes();
    let (neg, body) = match bytes[0] {
        b'-' => (true, &bytes[1..]),
        b'+' => (false, &bytes[1..]),
        _ => (false, bytes),
    };
    let (acc, scale) = parse_dec_body(body)?;
    let mantissa = if neg {
        acc.checked_neg().ok_or(err)?
    } else {
        acc
    };
    Ok(Decimal { mantissa, scale })
}

/// Format a `Decimal` canonically preserving its scale.
#[must_use]
pub fn format(d: Decimal) -> String {
    if d.scale == 0 {
        return d.mantissa.to_string();
    }
    let neg = d.mantissa < 0;
    let abs = d.mantissa.unsigned_abs();
    let div = pow10(d.scale).map_or(1_u128, i128::unsigned_abs);
    let whole = abs / div;
    let frac = abs % div;
    let width = usize::from(d.scale);
    let sign = if neg && (whole > 0 || frac > 0) {
        "-"
    } else {
        ""
    };
    format!("{sign}{whole}.{frac:0width$}")
}

fn align(a: Decimal, b: Decimal) -> Result<(i128, i128, u8), &'static str> {
    let err = prpl_diag::native::INVALID_DECIMAL;
    let s = a.scale.max(b.scale);
    let ma = a
        .mantissa
        .checked_mul(pow10(s - a.scale).ok_or(err)?)
        .ok_or(err)?;
    let mb = b
        .mantissa
        .checked_mul(pow10(s - b.scale).ok_or(err)?)
        .ok_or(err)?;
    Ok((ma, mb, s))
}

/// Exact decimal addition (`a + b`), automatically falling back to arbitrary-precision `BigDecimal`.
pub fn add(a: &str, b: &str) -> Result<String, &'static str> {
    if let (Ok(da), Ok(db)) = (parse(a), parse(b))
        && let Ok((ma, mb, scale)) = align(da, db)
        && let Some(mantissa) = ma.checked_add(mb)
    {
        return Ok(format(Decimal { mantissa, scale }));
    }
    big::big_add(a, b)
}

/// Exact decimal subtraction (`a - b`), automatically falling back to arbitrary-precision `BigDecimal`.
pub fn sub(a: &str, b: &str) -> Result<String, &'static str> {
    if let (Ok(da), Ok(db)) = (parse(a), parse(b))
        && let Ok((ma, mb, scale)) = align(da, db)
        && let Some(mantissa) = ma.checked_sub(mb)
    {
        return Ok(format(Decimal { mantissa, scale }));
    }
    big::big_sub(a, b)
}

/// Exact decimal multiplication (`a * b`), automatically falling back to arbitrary-precision `BigDecimal`.
pub fn mul(a: &str, b: &str) -> Result<String, &'static str> {
    if let (Ok(da), Ok(db)) = (parse(a), parse(b))
        && let Some(scale) = da.scale.checked_add(db.scale)
        && scale <= MAX_SCALE
        && let Some(mantissa) = da.mantissa.checked_mul(db.mantissa)
    {
        return Ok(format(Decimal { mantissa, scale }));
    }
    big::big_mul(a, b)
}

/// Exact decimal division (`a / b`) rounded half-away-from-zero to `scale` digits.
pub fn div(a: &str, b: &str, scale: u8) -> Result<String, &'static str> {
    let err = prpl_diag::native::INVALID_DECIMAL;
    if scale > MAX_SCALE {
        return Err(err);
    }
    let da = parse(a)?;
    let db = parse(b)?;
    if db.mantissa == 0 {
        return Err(prpl_diag::native::DECIMAL_DIV_ZERO);
    }
    let shift = i16::from(scale) + i16::from(db.scale) - i16::from(da.scale);
    let (num, den) = if shift >= 0 {
        let f = pow10(u8::try_from(shift).map_err(|_| err)?).ok_or(err)?;
        (da.mantissa.checked_mul(f).ok_or(err)?, db.mantissa)
    } else {
        let f = pow10(u8::try_from(-shift).map_err(|_| err)?).ok_or(err)?;
        (da.mantissa, db.mantissa.checked_mul(f).ok_or(err)?)
    };
    let q = num / den;
    let r = (num % den).abs();
    let rounded = if r.saturating_mul(2) >= den.abs() {
        if (num < 0) ^ (den < 0) { q - 1 } else { q + 1 }
    } else {
        q
    };
    Ok(format(Decimal {
        mantissa: rounded,
        scale,
    }))
}

/// Round a decimal string half-away-from-zero to `scale` fractional digits.
pub fn round(raw: &str, scale: u8) -> Result<String, &'static str> {
    let err = prpl_diag::native::INVALID_DECIMAL;
    if scale <= MAX_SCALE
        && let Ok(d) = parse(raw)
    {
        if d.scale <= scale
            && let Some(f) = pow10(scale - d.scale)
            && let Some(m) = d.mantissa.checked_mul(f)
        {
            return Ok(format(Decimal { mantissa: m, scale }));
        }
        if d.scale > scale
            && let Some(f) = pow10(d.scale - scale)
        {
            let q = d.mantissa / f;
            let r = (d.mantissa % f).abs();
            let mantissa = if r.saturating_mul(2) >= f {
                if d.mantissa < 0 { q - 1 } else { q + 1 }
            } else {
                q
            };
            return Ok(format(Decimal { mantissa, scale }));
        }
    }
    let _ = err;
    big::big_round(raw, usize::from(scale))
}

/// Compare two decimal strings numerically (`-1`, `0`, `1`).
pub fn cmp(a: &str, b: &str) -> Result<i64, &'static str> {
    if let (Ok(da), Ok(db)) = (parse(a), parse(b))
        && let Ok((ma, mb, _)) = align(da, db)
    {
        return Ok(match ma.cmp(&mb) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        });
    }
    big::big_cmp(a, b)
}

/// Negate a decimal string while preserving its exact scale.
pub fn neg(raw: &str) -> Result<String, &'static str> {
    sub("0", raw)
}

/// Divide two decimal strings to 18 fractional digits, trimming trailing fractional zeros.
pub fn div_auto(a: &str, b: &str) -> Result<String, &'static str> {
    let raw = div(a, b, 18)?;
    Ok(trim_trailing_zeros(raw))
}

fn trim_trailing_zeros(s: String) -> String {
    if !s.contains('.') {
        return s;
    }
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-" {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Raise a decimal string to an integer exponent (positive, zero, or negative).
pub fn pow(base: &str, exp: i64) -> Result<String, &'static str> {
    if exp == 0 {
        let _ = cmp(base, "0")?;
        return Ok("1".to_owned());
    }
    // Start at the leading one bit, then square once per remaining bit.
    let magnitude = exp.unsigned_abs();
    let mut acc = mul("1", base)?;
    for bit in (0..magnitude.ilog2()).rev() {
        acc = mul(&acc, &acc)?;
        if magnitude & (1 << bit) != 0 {
            acc = mul(&acc, base)?;
        }
    }
    if exp.is_negative() {
        div("1", &acc, 18)
    } else {
        Ok(acc)
    }
}

/// Convert an integer to a canonical decimal string.
#[must_use]
pub fn from_int(v: i64) -> String {
    v.to_string()
}

/// Convert a decimal string to `f64`.
pub fn to_float(raw: &str) -> Result<f64, &'static str> {
    let d = parse(raw)?;
    format(d)
        .parse::<f64>()
        .map_err(|_| prpl_diag::native::INVALID_DECIMAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_decimal_arithmetic_avoids_ieee754_drift() {
        assert_eq!(add("0.10", "0.20").expect("add"), "0.30");
        assert_eq!(cmp("0.30", "0.3").expect("cmp"), 0);
        assert_eq!(sub("10.00", "3.35").expect("sub"), "6.65");
        assert_eq!(mul("19.99", "3").expect("mul"), "59.97");
        assert_eq!(div("10", "3", 4).expect("div"), "3.3333");
        assert_eq!(round("2.345", 2).expect("round"), "2.35");
        assert_eq!(
            round(
                &mul("133.333333333333", "3.142857142857").expect("12dp mul"),
                12
            )
            .expect("12dp round"),
            "419.047619047599"
        );
        // Arbitrary-precision (>38-digit) BigDecimal fallback
        let big_a = "1234567890123456789012345678901234567890.12345678901234567890";
        let big_b = "9876543210987654321098765432109876543210.87654321098765432110";
        assert_eq!(
            add(big_a, big_b).expect("big add"),
            "11111111101111111110111111111011111111101.00000000000000000000"
        );
        assert_eq!(cmp(big_a, big_b).expect("big cmp"), -1);
        assert!(div("1", "0", 2).is_err());
        assert!(parse("12.3.4").is_err());
    }
}

#[test]
fn scaled_decimal_arithmetic() {
    assert_eq!(neg("1.250").unwrap(), "-1.250");
    assert_eq!(div_auto("3", "8").unwrap(), "0.375");
    assert_eq!(div_auto("20", "2").unwrap(), "10");
    assert_eq!(trim_trailing_zeros("120".into()), "120");
    for s in [".00", "-.00"] {
        assert_eq!(trim_trailing_zeros(s.into()), "0");
    }
}

#[test]
fn integer_powers_and_reciprocals() {
    assert_eq!(pow("1.20", 0).unwrap(), "1");
    assert_eq!(pow("-2", 5).unwrap(), "-32");
    assert_eq!(pow("2", 6).unwrap(), "64");
    assert_eq!(pow("3", 4).unwrap(), "81");
    assert_eq!(pow("2", -3).unwrap(), "0.125000000000000000");
    assert_eq!(pow("-1", i64::MIN).unwrap(), "1.000000000000000000");
    assert!(pow("invalid", 0).is_err());
    assert_eq!(pow("0", -1), Err(prpl_diag::native::DECIMAL_DIV_ZERO));
    assert_eq!(from_int(-5), "-5");
    assert_eq!(to_float("0.25").unwrap().to_bits(), 0.25_f64.to_bits());
}
