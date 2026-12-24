//! Finite piecewise interpolation over strictly increasing knots.
use crate::catalog::{StdMemberSpec, std_m};

/// Operations in the native and VM dispatch tables.
pub const NAMES: &[&str] = &["linear", "pchip"];
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "linear",
        "interpolate.linear(x: float[], y: float[], q: float | float[]): float | float[]",
        "Interpolate between neighboring knots in increasing x order. Pass one position or a list of positions within the data range.",
    ),
    std_m(
        "pchip",
        "interpolate.pchip(x: float[], y: float[], q: float | float[]): float | float[]",
        "Use a shape-preserving cubic through the knots. Queries must lie between the first and last x.",
    ),
];

/// Failures are reported at the call site.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// Bad shape, nonfinite sample or repeated or descending knot.
    Input,
    /// Position outside the closed domain.
    Domain,
    /// Nonfinite slope or value.
    Range,
}

fn finite(x: f64) -> Result<f64, Error> {
    x.is_finite().then_some(x).ok_or(Error::Range)
}

fn same(a: f64, b: f64) -> bool {
    a != 0.0 && b != 0.0 && a.is_sign_negative() == b.is_sign_negative()
}

// Scale the widths before addition and the slopes before division.
fn interior(before: f64, after: f64, left: f64, right: f64) -> f64 {
    if !same(left, right) {
        return 0.0;
    }
    let largest = before.max(after);
    let first = 2.0 * (after / largest) + before / largest;
    let second = after / largest + 2.0 * (before / largest);
    let scale = left.abs().min(right.abs());
    scale * ((first + second) / (first * (scale / left) + second * (scale / right)))
}

fn edge(before: f64, after: f64, left: f64, right: f64) -> f64 {
    let largest = before.max(after);
    let fraction = (before / largest) / (before / largest + after / largest);
    let slope = left + (fraction * left - fraction * right);
    if !same(slope, left) {
        0.0
    } else if !same(left, right) && slope.abs() > 3.0 * left.abs() {
        3.0 * left
    } else {
        slope
    }
}

fn derivatives(x: &[f64], y: &[f64]) -> Result<Vec<f64>, Error> {
    let mut slopes = Vec::with_capacity(x.len());
    let mut width = finite(x[1] - x[0])?;
    let mut delta = finite((y[1] - y[0]) / width)?;
    for j in 2..x.len() {
        let next = finite(x[j] - x[j - 1])?;
        let change = finite((y[j] - y[j - 1]) / next)?;
        if j == 2 {
            slopes.push(finite(edge(width, next, delta, change))?);
        }
        slopes.push(finite(interior(width, next, delta, change))?);
        if j == x.len() - 1 {
            slopes.push(finite(edge(next, width, change, delta))?);
        }
        width = next;
        delta = change;
    }
    Ok(slopes)
}

fn blend(left: f64, right: f64, t: f64) -> f64 {
    if same(left, right) {
        left + t * (right - left)
    } else {
        (1.0 - t) * left + t * right
    }
}

/// Validated input with optional reusable knot derivatives.
pub struct Curve<'a> {
    x: &'a [f64],
    y: &'a [f64],
    slopes: Vec<f64>,
}

impl<'a> Curve<'a> {
    /// Validate the complete series once per batch.
    pub fn new(x: &'a [f64], y: &'a [f64], cubic: bool) -> Result<Self, Error> {
        if !(2..=1 << 20).contains(&x.len())
            || x.len() != y.len()
            || !x.iter().chain(y).all(|v| v.is_finite())
            || x.windows(2).any(|p| p[0] >= p[1])
        {
            return Err(Error::Input);
        }
        let slopes = if cubic && x.len() > 2 {
            derivatives(x, y)?
        } else {
            Vec::new()
        };
        Ok(Self { x, y, slopes })
    }

    /// Find a single value without extrapolation.
    pub fn at(&self, q: f64) -> Result<f64, Error> {
        if !q.is_finite() {
            return Err(Error::Input);
        }
        if q < self.x[0] || q > self.x[self.x.len() - 1] {
            return Err(Error::Domain);
        }
        let j = self.x.partition_point(|value| *value < q);
        if self.x[j].partial_cmp(&q) == Some(std::cmp::Ordering::Equal) {
            return Ok(self.y[j]);
        }
        let width = self.x[j] - self.x[j - 1];
        let t = if width.is_finite() {
            (q - self.x[j - 1]) / width
        } else {
            (q * 0.5 - self.x[j - 1] * 0.5) / (self.x[j] * 0.5 - self.x[j - 1] * 0.5)
        };
        let (left, right) = (self.y[j - 1], self.y[j]);
        let result = if self.slopes.is_empty() {
            blend(left, right, t)
        } else {
            let u = 1.0 - t;
            let smooth = t * t * (3.0 - 2.0 * t);
            blend(left, right, smooth)
                + (width * (u * t)) * (u * self.slopes[j - 1] - t * self.slopes[j])
        };
        Ok(finite(result)?.clamp(left.min(right), left.max(right)))
    }
}
