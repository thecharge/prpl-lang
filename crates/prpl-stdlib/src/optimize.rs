//! Finite real solvers for scalar brackets and small vector models.

mod bounds;
mod bracket;
mod trust;
pub use bounds::{Minimum, minimize};
pub use bracket::{Root, brentq};
pub use trust::{Fit, least_squares};

pub use prpl_stdlib_meta::optimize::*;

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
