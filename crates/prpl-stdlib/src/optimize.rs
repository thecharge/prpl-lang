//! Finite real solvers for scalar brackets and small vector models.
use crate::catalog::{StdMemberSpec, std_m};

mod bounds;
mod bracket;
mod trust;
pub use bounds::{Minimum, minimize};
pub use bracket::{Root, brentq};
pub use trust::{Fit, least_squares};

/// Methods registered for std/optimize.
pub const NAMES: &[&str] = &["brentq", "minimize", "least_squares", "curve_fit", "root"];
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "brentq",
        "optimize.brentq(f: fn(float): float, left: float, right: float, tolerance: float, limit: int): record",
        "Bracket a zero with opposite signs at the endpoints. Read root, value, iterations and evaluations.",
    ),
    std_m(
        "minimize",
        "optimize.minimize(f: fn(float[]): float, gradient: fn(float[]): float[], start: float[], lower: float[], upper: float[], tolerance: float, limit: int): record",
        "Minimize a function inside box bounds with L-BFGS-B. Read solution, value, gradient, optimality, iterations and evaluations.",
    ),
    std_m(
        "least_squares",
        "optimize.least_squares(f: fn(float[]): float[], start: float[], tolerance: float, limit: int): record",
        "Minimize half the sum of squared residuals. Read solution, residuals, cost, optimality, iterations and evaluations.",
    ),
    std_m(
        "curve_fit",
        "optimize.curve_fit(model: fn(float, float[]): float, x: float[], y: float[], start: float[], tolerance: float, limit: int): record",
        "Fit model(x, parameters) to paired samples. Read solution, residuals, cost, optimality, iterations and evaluations.",
    ),
    std_m(
        "root",
        "optimize.root(f: fn(float[]): float[], start: float[], tolerance: float, limit: int): record",
        "Find a simultaneous zero for one residual per unknown. Read solution, residuals, cost, optimality, iterations and evaluations.",
    ),
];

/// Solver failures preserve callback control flow.
#[derive(Debug)]
pub enum Error<E> {
    /// Invalid dimensions, bounds or controls.
    Input,
    /// Neither endpoint is a root and no sign change exists.
    Bracket,
    /// Invalid callback output or nonfinite arithmetic.
    Value,
    /// Iterations exhausted or no progress possible.
    Limit,
    /// User exception.
    Callback(E),
}
type Outcome<T, E> = Result<T, Error<E>>;

/// Validated stopping criteria.
#[derive(Clone, Copy)]
pub struct Controls {
    tol: f64,
    limit: usize,
}
impl Controls {
    /// Check bounds before calling user functions.
    pub fn new(tol: f64, limit: usize) -> Option<Self> {
        ((1e-12..=0.1).contains(&tol) && (1..=1024).contains(&limit)).then_some(Self { tol, limit })
    }
}
fn finite<E>(x: f64) -> Outcome<f64, E> {
    x.is_finite().then_some(x).ok_or(Error::Value)
}
fn valid(x: &[f64], n: usize) -> bool {
    x.len() == n && x.iter().all(|v| v.is_finite())
}
fn check_start<E>(x: &[f64]) -> Outcome<(), E> {
    if (1..=32).contains(&x.len()) && valid(x, x.len()) {
        Ok(())
    } else {
        Err(Error::Input)
    }
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).fold(0.0, |acc, (x, y)| acc + x * y)
}
fn matvec(a: &[f64], x: &[f64]) -> Vec<f64> {
    a.chunks_exact(x.len()).map(|row| dot(row, x)).collect()
}
fn norm<E>(x: &[f64]) -> Outcome<f64, E> {
    crate::linalg::norm(x.iter().copied()).map_err(|_| Error::Value)
}

// The reduced Hessian and damped normal equations are symmetric positive definite.
// Return None if a pivot vanishes so the caller can increase damping or fall back.
fn solve(mut a: Vec<f64>, mut rhs: Vec<f64>) -> Option<Vec<f64>> {
    let n = rhs.len();
    for k in 0..n {
        let pivot = a[k * n + k];
        if pivot <= 0.0 || !pivot.is_finite() {
            return None;
        }
        for i in k + 1..n {
            let ratio = a[i * n + k] / pivot;
            for j in k + 1..n {
                a[i * n + j] -= ratio * a[k * n + j];
            }
            rhs[i] -= ratio * rhs[k];
        }
    }
    for i in (0..n).rev() {
        for j in i + 1..n {
            rhs[i] -= a[i * n + j] * rhs[j];
        }
        rhs[i] /= a[i * n + i];
    }
    valid(&rhs, n).then_some(rhs)
}
