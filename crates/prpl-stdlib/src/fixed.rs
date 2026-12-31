//! Deterministic Q16.16 fixed-point arithmetic and `relu_norm_q16` (`std/fixed`).

use crate::catalog::{StdMemberSpec, std_m};

/// Q16.16 scale factor (`1 << 16 = 65536`).
pub const Q16_ONE: i64 = 65_536;

/// Exported method names for C11 codegen and catalog checks.
pub const NAMES: &[&str] = &[
    "from_int",
    "from_float",
    "to_int",
    "to_float",
    "add",
    "sub",
    "mul",
    "div",
    "clamp",
    "relu_norm_q16",
];

/// Canonical catalog entries for `std/fixed`.
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "from_int",
        "fixed.from_int(n: int): int",
        "Convert an integer to Q16.16 fixed-point (saturating).",
    ),
    std_m(
        "from_float",
        "fixed.from_float(x: float): int",
        "Convert a finite float to Q16.16 fixed-point (round half away from zero).",
    ),
    std_m(
        "to_int",
        "fixed.to_int(q: int): int",
        "Convert Q16.16 fixed-point to integer via floor division by 65536.",
    ),
    std_m(
        "to_float",
        "fixed.to_float(q: int): float",
        "Convert Q16.16 fixed-point to IEEE-754 float.",
    ),
    std_m(
        "add",
        "fixed.add(a: int, b: int): int",
        "Saturating Q16.16 fixed-point addition.",
    ),
    std_m(
        "sub",
        "fixed.sub(a: int, b: int): int",
        "Saturating Q16.16 fixed-point subtraction.",
    ),
    std_m(
        "mul",
        "fixed.mul(a: int, b: int): int",
        "Exact wide Q16.16 fixed-point multiplication `(a * b) >> 16` (saturating).",
    ),
    std_m(
        "div",
        "fixed.div(a: int, b: int): int",
        "Exact wide Q16.16 fixed-point division `(a << 16) / b` (returns 0 on b == 0).",
    ),
    std_m(
        "clamp",
        "fixed.clamp(q: int, lo: int, hi: int): int",
        "Clamp Q16.16 value to closed interval [lo, hi].",
    ),
    std_m(
        "relu_norm_q16",
        "fixed.relu_norm_q16(xs: int[]): int[]",
        "Deterministic Q16.16 ReLU-Norm: clamp negatives to 0 and normalize sum to 65536.",
    ),
];

/// Convert integer to Q16.16 (saturating).
#[must_use]
pub const fn from_int(n: i64) -> i64 {
    n.saturating_mul(Q16_ONE)
}

/// Convert float to Q16.16 (0 on NaN, saturating on overflow).
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub fn from_float(x: f64) -> i64 {
    if x.is_nan() {
        return 0;
    }
    let scaled = libm::round(x * 65_536.0);
    if scaled >= (i64::MAX as f64) {
        i64::MAX
    } else if scaled <= (i64::MIN as f64) {
        i64::MIN
    } else {
        scaled as i64
    }
}

/// Convert Q16.16 to integer (`q >> 16`).
#[must_use]
pub const fn to_int(q: i64) -> i64 {
    q >> 16
}

/// Convert Q16.16 to float.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub const fn to_float(q: i64) -> f64 {
    (q as f64) / 65_536.0
}

/// Saturating Q16.16 addition.
#[must_use]
pub const fn add(a: i64, b: i64) -> i64 {
    a.saturating_add(b)
}

/// Saturating Q16.16 subtraction.
#[must_use]
pub const fn sub(a: i64, b: i64) -> i64 {
    a.saturating_sub(b)
}

/// Exact wide Q16.16 multiplication `(a * b) >> 16` (saturating).
#[must_use]
pub fn mul(a: i64, b: i64) -> i64 {
    let prod = (i128::from(a) * i128::from(b)) >> 16;
    i64::try_from(prod).unwrap_or(if prod < 0 { i64::MIN } else { i64::MAX })
}

/// Exact wide Q16.16 division `(a << 16) / b` (0 on `b == 0`, saturating).
#[must_use]
pub fn div(a: i64, b: i64) -> i64 {
    if b == 0 {
        return 0;
    }
    let quot = (i128::from(a) << 16) / i128::from(b);
    i64::try_from(quot).unwrap_or(if quot < 0 { i64::MIN } else { i64::MAX })
}

/// Clamp Q16.16 value to `[lo, hi]`.
#[must_use]
pub const fn clamp(q: i64, lo: i64, hi: i64) -> i64 {
    if q < lo {
        lo
    } else if q > hi {
        hi
    } else {
        q
    }
}

/// Deterministic Q16.16 ReLU-Norm (`max(0, x_i)` scaled so total is `65536`, or all zeros).
#[must_use]
pub fn relu_norm_q16(xs: &[i64]) -> Vec<i64> {
    let mut sum: i128 = 0;
    for &x in xs {
        if x > 0 {
            sum += i128::from(x);
        }
    }
    if sum == 0 {
        return vec![0; xs.len()];
    }
    xs.iter()
        .map(|&x| {
            if x <= 0 {
                0
            } else {
                let scaled = (i128::from(x) * i128::from(Q16_ONE)) / sum;
                i64::try_from(scaled).unwrap_or(i64::MAX)
            }
        })
        .collect()
}
