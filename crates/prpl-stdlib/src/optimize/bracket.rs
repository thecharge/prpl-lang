//! Safeguarded inverse interpolation on a sign-changing bracket.
use super::{Controls, Error, Outcome, finite};

/// Final estimate and actual work.
pub struct Root {
    /// Best abscissa.
    pub root: f64,
    /// Function at the returned point.
    pub value: f64,
    /// Completed refinements.
    pub iterations: usize,
    /// Callback calls.
    pub evaluations: usize,
}

#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}
impl Point {
    fn root(self, iterations: usize) -> Root {
        Root {
            root: self.x,
            value: self.y,
            iterations,
            evaluations: iterations + 2,
        }
    }
    fn sign(self, other: Self) -> bool {
        self.y.is_sign_negative() == other.y.is_sign_negative()
    }
}

struct Bracket {
    left: Point,
    best: Point,
    previous: Point,
    older: f64,
    bisected: bool,
}
impl Bracket {
    fn order(&mut self) {
        if self.left.y.abs() < self.best.y.abs() {
            std::mem::swap(&mut self.left, &mut self.best);
        }
    }
    fn proposal(&self) -> f64 {
        let (a, b, c) = (self.left, self.best, self.previous);
        if (a.y - c.y) == 0.0 || (b.y - c.y) == 0.0 {
            return b.x - b.y * (b.x - a.x) / (b.y - a.y);
        }
        let term = |p: Point, q: Point, r: Point| p.x * (q.y / (q.y - p.y)) * (r.y / (r.y - p.y));
        term(a, b, c) + term(b, a, c) + term(c, a, b)
    }
    fn next(&mut self, tolerance: f64) -> f64 {
        let candidate = self.proposal();
        let best = self.best.x;
        let mid = self.left.x.midpoint(best);
        let edge = mid.midpoint(self.left.x);
        let last = if self.bisected {
            best - self.previous.x
        } else {
            self.previous.x - self.older
        };
        self.bisected = !(candidate > edge.min(best)
            && candidate < edge.max(best)
            && (candidate - best).abs() < 0.5 * last.abs()
            && last.abs() > tolerance);
        if self.bisected { mid } else { candidate }
    }
    fn update(&mut self, p: Point) {
        self.older = self.previous.x;
        self.previous = self.best;
        if self.left.sign(p) {
            self.left = p;
        } else {
            self.best = p;
        }
        self.order();
    }
}

/// Keep a sign-changing bracket even after a rejected interpolation.
pub fn brentq<E>(
    left: f64,
    right: f64,
    controls: Controls,
    mut f: impl FnMut(f64) -> Result<f64, E>,
) -> Outcome<Root, E> {
    if !left.is_finite() || !right.is_finite() || left >= right {
        return Err(Error::Input);
    }
    let mut sample = |x| {
        Ok(Point {
            x,
            y: finite(f(x).map_err(Error::Callback)?)?,
        })
    };
    let a = sample(left)?;
    let b = sample(right)?;
    if let Some(p) = [a, b].into_iter().find(|p| p.y == 0.0) {
        return Ok(p.root(0));
    }
    if a.sign(b) {
        return Err(Error::Bracket);
    }
    let mut state = Bracket {
        left: a,
        best: b,
        previous: a,
        older: a.x,
        bisected: true,
    };
    state.order();
    for k in 0..=controls.limit {
        let tolerance = controls.tol * state.best.x.abs().max(1.0);
        if state.best.y == 0.0 || (state.best.x - state.left.x).abs() <= tolerance {
            return Ok(state.best.root(k));
        }
        if k == controls.limit {
            break;
        }
        let x = state.next(tolerance);
        state.update(sample(x)?);
    }
    Err(Error::Limit)
}
