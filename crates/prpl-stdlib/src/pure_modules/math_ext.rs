//! Extended IEEE-754 `std/math` constants and scalar utilities (`Task 18.7`).

/// Ratio of a circle's circumference to its diameter ($\pi$).
pub const PI: f64 = core::f64::consts::PI;
/// Full circle constant ($2\pi$).
pub const TAU: f64 = core::f64::consts::TAU;
/// Euler's number ($e$).
pub const E: f64 = core::f64::consts::E;
/// Natural logarithm of 2 ($\ln 2$).
pub const LN2: f64 = core::f64::consts::LN_2;
/// Natural logarithm of 10 ($\ln 10$).
pub const LN10: f64 = core::f64::consts::LN_10;
/// Square root of 2 ($\sqrt{2}$).
pub const SQRT2: f64 = core::f64::consts::SQRT_2;
/// Positive IEEE-754 infinity.
pub const INF: f64 = f64::INFINITY;
/// Negative IEEE-754 infinity.
pub const NEG_INF: f64 = f64::NEG_INFINITY;
/// Canonical IEEE-754 quiet NaN.
pub const NAN: f64 = f64::NAN;
/// Machine epsilon for binary64 ($2^{-52}$).
pub const EPSILON: f64 = f64::EPSILON;

/// Round to the nearest integer, half-way cases away from zero.
pub fn round(x: f64) -> f64 {
    libm::round(x)
}

/// Fractional part of `x` (`x - trunc(x)`), returning `0.0` for infinities and `NaN` for `NaN`.
pub fn fract(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x.is_infinite() {
        return libm::copysign(0.0, x);
    }
    x - libm::trunc(x)
}

/// Mathematical signum: `-1.0` for negative, `1.0` for positive, `±0.0` preserved, `NaN` for `NaN`.
pub fn sign(x: f64) -> f64 {
    if x.is_nan() || x == 0.0 {
        x
    } else if x > 0.0 {
        1.0
    } else {
        -1.0
    }
}

/// Clamp `x` to `[lo, hi]`. Returns `NaN` if any argument is `NaN` or `lo > hi`.
pub fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    if x.is_nan() || lo.is_nan() || hi.is_nan() || lo > hi {
        return f64::NAN;
    }
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Linear interpolation `a + (b - a) * t` with exact endpoints at `t == 0.0` and `t == 1.0`.
#[allow(clippy::float_cmp)]
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    if a.is_nan() || b.is_nan() || t.is_nan() {
        return f64::NAN;
    }
    if t == 0.0 {
        return a;
    }
    if t == 1.0 {
        return b;
    }
    libm::fma(t, b - a, a)
}

/// Floating-point remainder of `x / y` with the same sign as `x` (IEEE-754 / C `fmod`).
pub fn fmod(x: f64, y: f64) -> f64 {
    libm::fmod(x, y)
}

/// Non-negative greatest common divisor of two 64-bit signed integers.
#[allow(clippy::many_single_char_names)]
pub const fn gcd(a: i64, b: i64) -> i64 {
    let mut x = a.unsigned_abs();
    let mut y = b.unsigned_abs();
    while y != 0 {
        let r = x % y;
        x = y;
        y = r;
    }
    if x > i64::MAX as u64 {
        i64::MAX
    } else {
        x.cast_signed()
    }
}

/// Non-negative least common multiple of two 64-bit signed integers (saturating on overflow).
pub const fn lcm(a: i64, b: i64) -> i64 {
    if a == 0 || b == 0 {
        return 0;
    }
    let g = gcd(a, b).unsigned_abs();
    let ua = a.unsigned_abs() / g;
    let ub = b.unsigned_abs();
    match ua.checked_mul(ub) {
        Some(v) if v <= i64::MAX as u64 => v.cast_signed(),
        _ => i64::MAX,
    }
}

/// Convert degrees to radians.
pub fn to_radians(deg: f64) -> f64 {
    deg * (PI / 180.0)
}

/// Convert radians to degrees.
pub fn to_degrees(rad: f64) -> f64 {
    rad * (180.0 / PI)
}

/// Return `true` if `x` is IEEE-754 NaN.
pub const fn is_nan(x: f64) -> bool {
    x.is_nan()
}

/// Return `true` if `x` is positive or negative infinity.
pub const fn is_inf(x: f64) -> bool {
    x.is_infinite()
}

/// Return `true` if `x` is neither infinite nor NaN.
pub const fn is_finite(x: f64) -> bool {
    x.is_finite()
}

/// IEEE-754 minimum of two floats (propagates NaN, orders `-0.0 < +0.0`).
#[allow(clippy::float_cmp)]
pub fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if a == 0.0 && b == 0.0 {
        return if a.is_sign_negative() { a } else { b };
    }
    if a < b { a } else { b }
}

/// IEEE-754 maximum of two floats (propagates NaN, orders `+0.0 > -0.0`).
#[allow(clippy::float_cmp)]
pub fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if a == 0.0 && b == 0.0 {
        return if a.is_sign_negative() { b } else { a };
    }
    if a > b { a } else { b }
}

/// Natural logarithm (alias for `math.log`).
pub fn ln(x: f64) -> f64 {
    libm::log(x)
}

/// Raise `base` to an integer power `exp` via exact binary exponentiation.
pub fn powi(base: f64, exp: i64) -> f64 {
    if exp == 0 {
        return 1.0;
    }
    let mut e = exp.unsigned_abs();
    let mut acc = 1.0_f64;
    let mut b = base;
    while e > 0 {
        if (e & 1) != 0 {
            acc *= b;
        }
        e >>= 1;
        if e > 0 {
            b *= b;
        }
    }
    if exp < 0 { 1.0 / acc } else { acc }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_and_predicates() {
        assert!((TAU - 2.0 * PI).abs() < 1e-15);
        assert!((E - std::f64::consts::E).abs() < 1e-15);
        assert!((LN2 - std::f64::consts::LN_2).abs() < 1e-15);
        assert!((LN10 - std::f64::consts::LN_10).abs() < 1e-15);
        assert!((SQRT2 - std::f64::consts::SQRT_2).abs() < 1e-15);
        assert!(is_inf(INF) && is_inf(NEG_INF) && !is_finite(INF));
        assert!(is_nan(NAN) && !is_finite(NAN));
        assert!(is_finite(EPSILON) && EPSILON > 0.0);
    }

    #[test]
    fn rounding_and_sign() {
        assert_eq!(round(2.5).to_bits(), 3.0_f64.to_bits());
        assert_eq!(round(-2.5).to_bits(), (-3.0_f64).to_bits());
        assert!((fract(3.75) - 0.75).abs() < 1e-15);
        assert!((fract(-3.25) - (-0.25)).abs() < 1e-15);
        assert_eq!(fract(INF).to_bits(), 0.0_f64.to_bits());
        assert!(fract(NAN).is_nan());
        assert_eq!(sign(-42.0).to_bits(), (-1.0_f64).to_bits());
        assert_eq!(sign(42.0).to_bits(), 1.0_f64.to_bits());
        assert_eq!(sign(0.0).to_bits(), 0.0_f64.to_bits());
        assert!(sign(NAN).is_nan());
    }

    #[test]
    fn clamp_lerp_and_fmod() {
        assert_eq!(clamp(5.0, 0.0, 3.0).to_bits(), 3.0_f64.to_bits());
        assert_eq!(clamp(-2.0, 0.0, 3.0).to_bits(), 0.0_f64.to_bits());
        assert_eq!(clamp(1.5, 0.0, 3.0).to_bits(), 1.5_f64.to_bits());
        assert!(clamp(1.0, 3.0, 0.0).is_nan());
        assert_eq!(lerp(10.0, 20.0, 0.0).to_bits(), 10.0_f64.to_bits());
        assert_eq!(lerp(10.0, 20.0, 1.0).to_bits(), 20.0_f64.to_bits());
        assert!((lerp(10.0, 20.0, 0.25) - 12.5).abs() < 1e-15);
        assert!((fmod(5.5, 2.0) - 1.5).abs() < 1e-15);
        assert!((fmod(-5.5, 2.0) - (-1.5)).abs() < 1e-15);
    }

    #[test]
    fn integer_gcd_lcm_and_angles() {
        assert_eq!(gcd(48, 18), 6);
        assert_eq!(gcd(-48, 18), 6);
        assert_eq!(gcd(0, 7), 7);
        assert_eq!(lcm(12, 18), 36);
        assert_eq!(lcm(0, 18), 0);
        assert!((to_radians(180.0) - PI).abs() < 1e-15);
        assert!((to_degrees(PI) - 180.0).abs() < 1e-15);
    }
}
