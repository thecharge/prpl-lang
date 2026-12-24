//! Bounded adaptive integration for finite intervals and scalar ODEs.
use crate::catalog::{StdMemberSpec, std_m};
pub mod weights;
use weights::{ERRORS, GAUSS, KRONROD, NODES, STAGES, TIMES};

/// Hosted integration functions.
pub const NAMES: &[&str] = &["quad", "solve_ivp"];
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "quad",
        "integrate.quad(f: fn(float): float, a: float, b: float, tolerance: float, limit: int): record",
        "Integrate f between a and b. Limit subintervals to 1 through 4096. Read value, error, intervals and evaluations.",
    ),
    std_m(
        "solve_ivp",
        "integrate.solve_ivp(f: fn(float, float): float, start: float, end: float, initial: float, tolerance: float, limit: int): record",
        "Solve y' = f(t,y) with adaptive RK45. Limit attempts to 1 through 4096. Read times, values, steps, attempts and evaluations.",
    ),
];

/// Preserve callback exceptions across the numerical kernel.
#[derive(Debug)]
pub enum Error<E> {
    /// Invalid endpoint or control.
    Input,
    /// Nonfinite sample or arithmetic overflow.
    Range,
    /// Insufficient work or time resolution.
    Limit,
    /// Callback failed.
    Callback(E),
}

/// Integration controls shared by both methods.
#[derive(Clone, Copy)]
pub struct Domain {
    start: f64,
    end: f64,
    tol: f64,
    limit: usize,
}

impl Domain {
    /// Check inputs before any allocation or function evaluation.
    pub fn new(start: f64, end: f64, tol: f64, limit: usize) -> Option<Self> {
        if !start.is_finite()
            || !end.is_finite()
            || !(1e-14..1.0).contains(&tol)
            || !(1..=4096).contains(&limit)
        {
            return None;
        }
        Some(Self {
            start,
            end,
            tol,
            limit,
        })
    }
}

// A tolerance comparison can skip a short interval at a large time origin.
fn same(a: f64, b: f64) -> bool {
    a.partial_cmp(&b) == Some(std::cmp::Ordering::Equal)
}

fn finite<E>(x: f64) -> Result<f64, Error<E>> {
    x.is_finite().then_some(x).ok_or(Error::Range)
}

struct Interval {
    a: f64,
    b: f64,
    value: f64,
    error: f64,
}

fn panel<E>(
    f: &mut impl FnMut(f64) -> Result<f64, E>,
    a: f64,
    b: f64,
) -> Result<Interval, Error<E>> {
    let center = a.midpoint(b);
    let half = b.midpoint(-a);
    if same(center, a) || same(center, b) {
        return Err(Error::Limit);
    }
    let mut sample = |x| finite(f(x).map_err(Error::Callback)?);
    let mid = sample(center)?;
    let mut low = mid * GAUSS[3];
    let mut high = mid * KRONROD[7];
    let mut magnitude = high.abs();
    for j in 0..7 {
        let offset = half * NODES[j];
        let left = sample(center - offset)?;
        let right = sample(center + offset)?;
        let pair = left + right;
        if j % 2 == 1 {
            low += GAUSS[j / 2] * pair;
        }
        high += KRONROD[j] * pair;
        magnitude += KRONROD[j] * (left.abs() + right.abs());
    }
    let value = finite(high * half)?;
    let floor = finite(32.0 * f64::EPSILON * magnitude * half.abs())?;
    let error = finite((high - low) * half)?.abs().max(floor);
    Ok(Interval { a, b, value, error })
}

/// Integral, error estimate and cost.
#[derive(Default)]
pub struct Integral {
    /// Signed area.
    pub value: f64,
    /// Sum of local absolute error estimates.
    pub error: f64,
    /// Final panel count.
    pub intervals: usize,
}

fn estimate<E>(parts: &[Interval]) -> Result<(Integral, usize), Error<E>> {
    let mut result = Integral {
        intervals: parts.len(),
        ..Integral::default()
    };
    let mut worst = 0;
    for (i, p) in parts.iter().enumerate() {
        result.value = finite(result.value + p.value)?;
        result.error = finite(result.error + p.error)?;
        if p.error > parts[worst].error {
            worst = i;
        }
    }
    Ok((result, worst))
}

/// Bisect the panel with the largest local estimate until the total meets tolerance.
pub fn quad<E>(d: Domain, mut f: impl FnMut(f64) -> Result<f64, E>) -> Result<Integral, Error<E>> {
    if same(d.start, d.end) {
        return Ok(Integral::default());
    }
    let mut parts = Vec::with_capacity(d.limit);
    parts.push(panel(&mut f, d.start, d.end)?);
    loop {
        let (result, index) = estimate(&parts)?;
        if result.error <= d.tol * result.value.abs().max(1.0) {
            return Ok(result);
        }
        if parts.len() == d.limit {
            return Err(Error::Limit);
        }
        let Interval { a, b, .. } = parts[index];
        let mid = a.midpoint(b);
        parts[index] = panel(&mut f, a, mid)?;
        parts.push(panel(&mut f, mid, b)?);
    }
}

/// Accepted points and total attempted steps.
pub struct Trajectory {
    /// Time at each accepted state, including the initial point.
    pub times: Vec<f64>,
    /// Scalar state values in time order.
    pub values: Vec<f64>,
    /// Includes rejected steps.
    pub attempts: usize,
}

fn trial<E>(
    sample: &mut impl FnMut(f64, f64) -> Result<f64, E>,
    t: f64,
    end: f64,
    y: f64,
) -> Result<(f64, f64), Error<E>> {
    let h = finite(end - t)?;
    if h == 0.0 {
        return Err(Error::Limit);
    }
    let mut stages = [0.0; 7];
    let mut offset = 0;
    let mut next = y;
    let mut error = 0.0;
    for i in 0..7 {
        let mut slope = 0.0;
        for &v in &stages[..i] {
            slope += STAGES[offset] * v;
            offset += 1;
        }
        next = finite(y + h * slope)?;
        let time = if i >= 5 {
            end
        } else {
            finite(t + h * TIMES[i])?
        };
        stages[i] = finite(sample(time, next).map_err(Error::Callback)?)?;
        error += ERRORS[i] * stages[i];
    }
    Ok((next, finite(h * error)?.abs()))
}

/// Advance a scalar initial value problem, keeping each accepted time exactly once.
pub fn solve_ivp<E>(
    domain: Domain,
    initial: f64,
    mut sample: impl FnMut(f64, f64) -> Result<f64, E>,
) -> Result<Trajectory, Error<E>> {
    if !initial.is_finite() {
        return Err(Error::Input);
    }
    let mut out = Trajectory {
        times: Vec::with_capacity(domain.limit + 1),
        values: Vec::with_capacity(domain.limit + 1),
        attempts: 0,
    };
    let (mut t, mut y) = (domain.start, initial);
    out.times.push(t);
    out.values.push(y);
    let mut h = finite(domain.end - t)?;
    while !same(t, domain.end) {
        if out.attempts == domain.limit {
            return Err(Error::Limit);
        }
        out.attempts += 1;
        let end = if h.abs() >= (domain.end - t).abs() {
            domain.end
        } else {
            t + h
        };
        let (next, error) = trial(&mut sample, t, end, y)?;
        let target = domain.tol * y.abs().max(next.abs()).max(1.0);
        if error > target {
            h *= 0.5;
            continue;
        }
        t = end;
        y = next;
        out.times.push(t);
        out.values.push(y);
        if error < target / 32.0 {
            h *= 2.0;
        }
    }
    Ok(out)
}
