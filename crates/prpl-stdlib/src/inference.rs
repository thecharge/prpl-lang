//! Finite sample statistics with two-sided probabilities.
use crate::catalog::{StdMemberSpec, std_m};

/// Standard statistics operations.
pub const NAMES: &[&str] = &[
    "mean",
    "median",
    "variance",
    "stddev",
    "normal_cdf",
    "zscore",
    "pearsonr",
    "ttest_ind",
    "linregress",
    "welford",
    "mahalanobis_diag",
    "centered_cos_i8",
];
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "mean",
        "stats.mean(xs: float[]): float",
        "Arithmetic mean using deterministic tree sum.",
    ),
    std_m(
        "median",
        "stats.median(xs: float[]): float",
        "Median value using total float ordering.",
    ),
    std_m(
        "variance",
        "stats.variance(xs: float[]): float",
        "Population variance.",
    ),
    std_m(
        "stddev",
        "stats.stddev(xs: float[]): float",
        "Population standard deviation.",
    ),
    std_m(
        "normal_cdf",
        "stats.normal_cdf(x: float): float",
        "Probability that a standard normal sample is at most x.",
    ),
    std_m(
        "zscore",
        "stats.zscore(samples: float[]): float[]",
        "Subtract the mean and divide by population standard deviation. Use at least two varying values.",
    ),
    std_m(
        "pearsonr",
        "stats.pearsonr(x: float[], y: float[]): record",
        "Compare two varying series. Return statistic, two-sided pvalue and iterations.",
    ),
    std_m(
        "ttest_ind",
        "stats.ttest_ind(x: float[], y: float[]): record",
        "Compare two independent means using Welch's test. Return statistic, df, two-sided pvalue and iterations.",
    ),
    std_m(
        "linregress",
        "stats.linregress(x: float[], y: float[]): record",
        "Fit a line. Return slope, intercept, rvalue, two-sided pvalue, stderr, intercept_stderr and iterations.",
    ),
    std_m(
        "welford",
        "stats.welford(xs: float[]): { count: int, mean: float, variance: float, stddev: float }",
        "Single-pass Welford online mean, population variance, and standard deviation.",
    ),
    std_m(
        "mahalanobis_diag",
        "stats.mahalanobis_diag(x: float[], mean: float[], var: float[]): float",
        "Diagonal Mahalanobis distance with variance floor 1e-12.",
    ),
    std_m(
        "centered_cos_i8",
        "stats.centered_cos_i8(a: int[], b: int[], mean: int[]): float",
        "Centered SQ8 cosine similarity with zero-norm dead-zone guard.",
    ),
];
/// Number of inputs to a hosted operation. Earlier reductions remain available separately.
#[must_use]
pub fn arity(method: &str) -> Option<usize> {
    match method {
        "normal_cdf" | "zscore" | "welford" => Some(1),
        "pearsonr" | "ttest_ind" | "linregress" => Some(2),
        "mahalanobis_diag" | "centered_cos_i8" => Some(3),
        _ => None,
    }
}

/// Statistical failures are reported at the call site.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// Invalid size or nonfinite observations.
    Input,
    /// No variance for the requested test.
    Constant,
    /// An output cannot be represented.
    Range,
    /// Probability fraction exceeded its budget.
    Convergence,
}

/// Probability under a standard normal distribution.
pub fn normal_cdf(x: f64) -> Result<f64, Error> {
    if !x.is_finite() {
        return Err(Error::Input);
    }
    Ok(0.5 * libm::erfc(-x * std::f64::consts::FRAC_1_SQRT_2))
}

/// Single-pass Welford online mean, population variance, and standard deviation.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn welford(xs: &[f64]) -> (i64, f64, f64, f64) {
    let mut n: i64 = 0;
    let mut mean = 0.0_f64;
    let mut m2 = 0.0_f64;
    for &x in xs {
        n += 1;
        let delta = x - mean;
        mean += delta / (n as f64);
        let delta2 = x - mean;
        m2 += delta * delta2;
    }
    if n == 0 {
        return (0, 0.0, 0.0, 0.0);
    }
    let var = m2 / (n as f64);
    (n, mean, var, libm::sqrt(var.max(0.0)))
}

/// Diagonal Mahalanobis distance `sqrt(sum((x[i] - mean[i])^2 / max(var[i], 1e-12)))`.
#[must_use]
pub fn mahalanobis_diag(x: &[f64], mean: &[f64], var: &[f64]) -> f64 {
    let n = x.len().min(mean.len()).min(var.len());
    let mut acc = 0.0_f64;
    for i in 0..n {
        let d = x[i] - mean[i];
        let v = if var[i] > 1e-12 { var[i] } else { 1e-12 };
        acc += (d * d) / v;
    }
    libm::sqrt(acc)
}

/// Centered SQ8 cosine similarity with zero-norm dead-zone guard.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn centered_cos_i8(a: &[i64], b: &[i64], mean: &[i64]) -> f64 {
    let n = a.len().min(b.len()).min(mean.len());
    let mut dot: i128 = 0;
    let mut na: i128 = 0;
    let mut nb: i128 = 0;
    for i in 0..n {
        let ca = i128::from(a[i]) - i128::from(mean[i]);
        let cb = i128::from(b[i]) - i128::from(mean[i]);
        dot += ca * cb;
        na += ca * ca;
        nb += cb * cb;
    }
    if na == 0 || nb == 0 {
        return 0.0;
    }
    (dot as f64) / libm::sqrt((na as f64) * (nb as f64))
}

fn finite(x: f64) -> Result<f64, Error> {
    x.is_finite().then_some(x).ok_or(Error::Range)
}

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).expect("bounded sample count"))
}

fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut total, mut correction) = (0.0_f64, 0.0_f64);
    for x in values {
        let next = total + x;
        correction += if total.abs() >= x.abs() {
            (total - next) + x
        } else {
            (x - next) + total
        };
        total = next;
    }
    total + correction
}

struct Centered {
    mean: f64,
    squares: f64,
    exponent: i32,
    n: f64,
}

fn center(data: &mut [f64]) -> Result<Centered, Error> {
    if !(2..=1 << 20).contains(&data.len()) || !data.iter().all(|x| x.is_finite()) {
        return Err(Error::Input);
    }
    Ok(center_finite(data, count(data.len())))
}

/// Compute the mean and sample deviation for a finite column. Reuses its scratch space.
pub fn sample_moments(data: &mut [f64]) -> Result<(f64, f64), Error> {
    if data.len() < 2 || !data.iter().all(|x| x.is_finite()) {
        return Err(Error::Input);
    }
    let len = i64::try_from(data.len()).map_err(|_| Error::Range)?;
    let n = crate::array::exact_float(len).map_err(|_| Error::Range)?;
    let sample = center_finite(data, n);
    let mean = finite(libm::ldexp(sample.mean, sample.exponent))?;
    let std = finite(libm::ldexp(
        libm::sqrt(sample.squares / (n - 1.0)),
        sample.exponent,
    ))?;
    Ok((mean, std))
}

fn center_finite(data: &mut [f64], n: f64) -> Centered {
    let largest = data.iter().fold(0.0_f64, |acc, x| acc.max(x.abs()));
    let exponent = if largest == 0.0 {
        -1074
    } else {
        libm::frexp(largest).1
    };
    for x in data.iter_mut() {
        *x = libm::ldexp(*x, -exponent);
    }
    let origin = data[0];
    let offset = sum(data.iter().map(|x| x - origin)) / n;
    let mean = sum(data.iter().copied()) / n;
    for x in data.iter_mut() {
        *x = (*x - origin) - offset;
    }
    let squares = sum(data.iter().map(|x| x * x));
    Centered {
        mean,
        squares,
        exponent,
        n,
    }
}

/// Standardize a private copy without squaring unscaled inputs.
pub fn zscore(mut data: Vec<f64>) -> Result<Vec<f64>, Error> {
    let sample = center(&mut data)?;
    if sample.squares == 0.0 {
        return Err(Error::Constant);
    }
    let spread = libm::sqrt(sample.squares / sample.n);
    for x in &mut data {
        *x /= spread;
    }
    Ok(data)
}

// Modified Lentz recurrence for the regularized incomplete beta function.
fn safe_denominator(x: f64) -> f64 {
    if x.abs() < 1e-290 {
        1e-290_f64.copysign(x)
    } else {
        x
    }
}

fn beta_fraction(a: f64, b: f64, x: f64, limit: u32) -> Result<(f64, u32), Error> {
    let mut upper = 1.0;
    let mut lower = 1.0 / safe_denominator(1.0 - (a + b) * x / (a + 1.0));
    let mut value = lower;
    for step in 1..=limit {
        let index = f64::from(step);
        let twice = 2.0 * index;
        let even = index * (b - index) * x / ((a + twice - 1.0) * (a + twice));
        let odd = -(a + index) * (a + b + index) * x / ((a + twice) * (a + twice + 1.0));
        let mut delta = 0.0;
        for term in [even, odd] {
            lower = 1.0 / safe_denominator(1.0 + term * lower);
            upper = safe_denominator(1.0 + term / upper);
            delta = upper * lower;
            value *= delta;
        }
        if (delta - 1.0).abs() <= 8.0 * f64::EPSILON {
            return Ok((value, step));
        }
    }
    Err(Error::Convergence)
}

// Avoid cancellation in log Gamma(a+1/2) - log Gamma(a) for large samples.
fn log_ratio(mut a: f64) -> f64 {
    let mut shift = 0.0;
    while a < 64.0 {
        shift += libm::log1p(-0.5 / (a + 0.5));
        a += 1.0;
    }
    let inverse = 1.0 / a;
    let square = inverse * inverse;
    shift
        + 0.5 * libm::log(a)
        + inverse
            * (-0.125 + square * (1.0 / 192.0 + square * (-1.0 / 640.0 + square * 17.0 / 14336.0)))
}

fn probability(df: f64, x: f64, complement: f64) -> Result<(f64, u32), Error> {
    if x <= 0.0 {
        return Ok((0.0, 0));
    }
    if complement <= 0.0 {
        return Ok((1.0, 0));
    }
    let shape = df * 0.5;
    let log_x = if x < 0.5 {
        libm::log(x)
    } else {
        libm::log1p(-complement)
    };
    let scale = libm::exp(
        log_ratio(shape) - 0.5 * libm::log(std::f64::consts::PI)
            + shape * log_x
            + 0.5 * libm::log(complement),
    );
    let (value, steps) = if x < (shape + 1.0) / (shape + 2.5) {
        let (part, n) = beta_fraction(shape, 0.5, x, 256)?;
        (scale * part / shape, n)
    } else {
        let (part, n) = beta_fraction(0.5, shape, complement, 256)?;
        (1.0 - scale * part / 0.5, n)
    };
    Ok((finite(value)?.clamp(0.0, 1.0), steps))
}

/// One statistical test or fitted line. Named fields follow the operation's catalog.
pub struct Estimate {
    /// Real coefficients and probability.
    pub fields: Vec<(&'static str, f64)>,
    /// Number of continued fraction steps, zero for an exact endpoint.
    pub iterations: u32,
}

fn welch(a: &Centered, b: &Centered) -> Result<Estimate, Error> {
    let exponent = a.exponent.max(b.exponent);
    let scale_a = libm::ldexp(1.0, a.exponent - exponent);
    let scale_b = libm::ldexp(1.0, b.exponent - exponent);
    let first = scale_a * scale_a * a.squares / (a.n * (a.n - 1.0));
    let second = scale_b * scale_b * b.squares / (b.n * (b.n - 1.0));
    let total = first + second;
    if total == 0.0 {
        return Err(if a.squares + b.squares == 0.0 {
            Error::Constant
        } else {
            Error::Range
        });
    }
    let p = first / total;
    let q = second / total;
    let df = 1.0 / (p * p / (a.n - 1.0) + q * q / (b.n - 1.0));
    let statistic = finite((a.mean * scale_a - b.mean * scale_b) / libm::sqrt(total))?;
    let ratio = statistic / libm::sqrt(df);
    let denom = 1.0 + ratio * ratio;
    let complement = if ratio.abs() > 1.0 {
        1.0 - 1.0 / denom
    } else {
        ratio * ratio / denom
    };
    let (prob, iterations) = probability(df, 1.0 / denom, complement)?;
    Ok(Estimate {
        fields: vec![("statistic", statistic), ("df", df), ("pvalue", prob)],
        iterations,
    })
}

fn correlation(a: &Centered, b: &Centered, cross: f64) -> f64 {
    if b.squares == 0.0 {
        0.0
    } else if a.n < 3.0 {
        cross.signum()
    } else {
        (cross / libm::sqrt(a.squares * b.squares)).clamp(-1.0, 1.0)
    }
}

fn paired(method: &str, a: &Centered, b: &Centered, cross: f64) -> Result<Estimate, Error> {
    if a.squares == 0.0 || (b.squares == 0.0 && method == "pearsonr") {
        return Err(Error::Constant);
    }
    let coefficient = correlation(a, b, cross);
    let unexplained = (1.0 - coefficient) * (1.0 + coefficient);
    let (prob, iterations) = if a.n > 2.0 {
        // SciPy 1.15.3 protects only the regression t statistic at perfect fits.
        let guard = if method == "linregress" { 1e-20 } else { 0.0 };
        let denominator = (1.0 - coefficient + guard) * (1.0 + coefficient + guard);
        let squared = coefficient * coefficient;
        let total = denominator + squared;
        probability(a.n - 2.0, denominator / total, squared / total)?
    } else {
        (
            if method == "pearsonr" || b.squares == 0.0 {
                1.0
            } else {
                0.0
            },
            0,
        )
    };
    if method == "pearsonr" {
        return Ok(Estimate {
            fields: vec![("statistic", coefficient), ("pvalue", prob)],
            iterations,
        });
    }
    let gradient = cross / a.squares;
    let uncertainty = if a.n > 2.0 {
        libm::sqrt(unexplained * b.squares / (a.squares * (a.n - 2.0)))
    } else {
        0.0
    };
    let stderr = finite(libm::ldexp(uncertainty, b.exponent - a.exponent))?;
    let intercept_err = uncertainty * libm::sqrt(a.squares / a.n + a.mean * a.mean);
    let fields = vec![
        (
            "slope",
            finite(libm::ldexp(gradient, b.exponent - a.exponent))?,
        ),
        (
            "intercept",
            finite(libm::ldexp(b.mean - gradient * a.mean, b.exponent))?,
        ),
        ("rvalue", coefficient),
        ("pvalue", prob),
        ("stderr", stderr),
        (
            "intercept_stderr",
            finite(libm::ldexp(intercept_err, b.exponent))?,
        ),
    ];
    Ok(Estimate { fields, iterations })
}

/// Evaluate a correlation, Welch test or straight line fit using private input copies.
pub fn compare(method: &str, x: &mut [f64], y: &mut [f64]) -> Result<Estimate, Error> {
    let a = center(x)?;
    let b = center(y)?;
    if method == "ttest_ind" {
        return welch(&a, &b);
    }
    if x.len() != y.len() || !matches!(method, "linregress" | "pearsonr") {
        return Err(Error::Input);
    }
    paired(method, &a, &b, sum(x.iter().zip(y).map(|(u, v)| u * *v)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn probability_exhaustion_is_a_failure() {
        assert_eq!(beta_fraction(5.0, 0.5, 0.5, 1), Err(Error::Convergence));
        assert!(beta_fraction(5.0, 0.5, 0.5, 256).is_ok());
    }
}
