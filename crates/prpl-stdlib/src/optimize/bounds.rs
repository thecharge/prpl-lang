//! Limited-memory BFGS with box constraints, generalized Cauchy point and free-variable solve.
use super::{Controls, Error, Outcome, check_start, dot, finite, matvec, norm, solve, valid};

/// A feasible point meeting the projected gradient bound.
pub struct Minimum {
    /// Final parameters.
    pub solution: Vec<f64>,
    /// Objective at the solution.
    pub value: f64,
    /// Full gradient before projection.
    pub gradient: Vec<f64>,
    /// Projected gradient infinity norm.
    pub optimality: f64,
    /// Accepted steps.
    pub iterations: usize,
    /// Objective and gradient calls combined.
    pub evaluations: usize,
}

struct Pair {
    step: Vec<f64>,
    change: Vec<f64>,
    curvature: f64,
}

#[derive(Default)]
struct Memory(Vec<Pair>);
impl Memory {
    fn update<E>(&mut self, old: &Point, new: &Point) -> Outcome<(), E> {
        let step = difference(&new.x, &old.x);
        let change = difference(&new.grad, &old.grad);
        let curvature = finite(dot(&step, &change))?;
        if curvature > 1e-12 * norm(&step)? * norm(&change)? {
            if self.0.len() == 5 {
                self.0.remove(0);
            }
            self.0.push(Pair {
                step,
                change,
                curvature,
            });
        }
        Ok(())
    }

    fn hessian<E>(&self, n: usize) -> Outcome<Vec<f64>, E> {
        let mut a = vec![0.0; n * n];
        let scale = self
            .0
            .last()
            .map_or(1.0, |p| dot(&p.change, &p.change) / p.curvature);
        for i in 0..n {
            a[i * n + i] = finite(scale)?;
        }
        for p in &self.0 {
            let projected = matvec(&a, &p.step);
            let denominator = finite(dot(&projected, &p.step))?;
            if denominator <= 0.0 {
                return Err(Error::Limit);
            }
            for i in 0..n {
                for j in 0..n {
                    let delta = p.change[i] * p.change[j] / p.curvature
                        - projected[i] * projected[j] / denominator;
                    a[i * n + j] = finite(a[i * n + j] + delta)?;
                }
            }
        }
        Ok(a)
    }
}

fn difference(a: &[f64], b: &[f64]) -> Vec<f64> {
    a.iter().zip(b).map(|(x, y)| x - y).collect()
}

struct Bounds<'a> {
    lo: &'a [f64],
    hi: &'a [f64],
}
struct Point {
    x: Vec<f64>,
    value: f64,
    grad: Vec<f64>,
}

impl Bounds<'_> {
    fn clamp(&self, i: usize, x: f64) -> f64 {
        x.clamp(self.lo[i], self.hi[i])
    }

    fn optimality(&self, p: &Point) -> f64 {
        p.x.iter().enumerate().fold(0.0, |best, (i, x)| {
            best.max((x - self.clamp(i, x - p.grad[i])).abs())
        })
    }

    fn path(&self, p: &Point) -> (Vec<f64>, Vec<f64>) {
        let mut d: Vec<_> = p.grad.iter().map(|g| -g).collect();
        let mut times = vec![f64::INFINITY; d.len()];
        for (i, v) in d.iter_mut().enumerate() {
            if *v == 0.0 {
                continue;
            }
            let edge = if *v < 0.0 { self.lo[i] } else { self.hi[i] };
            times[i] = (edge - p.x[i]) / *v;
            if times[i] <= 0.0 {
                *v = 0.0;
            }
        }
        (d, times)
    }

    fn cauchy<E>(&self, p: &Point, a: &[f64]) -> Outcome<Vec<f64>, E> {
        let (mut d, times) = self.path(p);
        let mut x = p.x.clone();
        let mut time = 0.0;
        for _ in 0..=x.len() {
            let next = times
                .iter()
                .copied()
                .filter(|&t| t > time)
                .fold(f64::INFINITY, f64::min);
            let bd = matvec(a, &d);
            let slope = finite(dot(&p.grad, &d) + dot(&difference(&x, &p.x), &bd))?;
            let bend = finite(dot(&d, &bd))?;
            if slope >= 0.0 || bend <= 0.0 {
                break;
            }
            let delta = finite(-slope / bend)?.min(next - time);
            for (i, v) in x.iter_mut().enumerate() {
                *v = self.clamp(i, *v + delta * d[i]);
                if times[i] <= next && delta >= next - time && d[i] != 0.0 {
                    *v = if d[i] < 0.0 { self.lo[i] } else { self.hi[i] };
                    d[i] = 0.0;
                }
            }
            if delta < next - time {
                break;
            }
            time = next;
        }
        Ok(x)
    }

    fn direction<E>(&self, p: &Point, a: &[f64]) -> Outcome<Vec<f64>, E> {
        let x = self.cauchy(p, a)?;
        let first = difference(&x, &p.x);
        let active: Vec<_> = (0..x.len())
            .filter(|&i| x[i] > self.lo[i] && x[i] < self.hi[i])
            .collect();
        if active.is_empty() {
            return Ok(first);
        }
        let shift = matvec(a, &first);
        let mut reduced = Vec::new();
        let mut rhs = Vec::new();
        for &i in &active {
            rhs.push(-p.grad[i] - shift[i]);
            for &j in &active {
                reduced.push(a[i * x.len() + j]);
            }
        }
        let Some(step) = solve(reduced, rhs) else {
            return Ok(first);
        };
        let mut d = first.clone();
        for (&i, dx) in active.iter().zip(step) {
            d[i] = self.clamp(i, x[i] + dx) - p.x[i];
        }
        Ok(if dot(&d, &p.grad) < 0.0 { d } else { first })
    }
}

struct Objective<F> {
    sample: F,
    calls: usize,
}
impl<E, F: FnMut(&[f64]) -> Result<(f64, Vec<f64>), E>> Objective<F> {
    fn evaluate(&mut self, x: Vec<f64>) -> Outcome<Point, E> {
        let (value, grad) = (self.sample)(&x).map_err(Error::Callback)?;
        self.calls += 2;
        if !valid(&grad, x.len()) {
            return Err(Error::Value);
        }
        Ok(Point {
            x,
            value: finite(value)?,
            grad,
        })
    }
    fn search(&mut self, bounds: &Bounds<'_>, p: &Point, dir: &[f64]) -> Outcome<Point, E> {
        let slope = finite(dot(&p.grad, dir))?;
        if slope >= 0.0 {
            return Err(Error::Limit);
        }
        let mut factor = 1.0;
        for _ in 0..48 {
            let x =
                p.x.iter()
                    .enumerate()
                    .map(|(i, x)| bounds.clamp(i, x + factor * dir[i]))
                    .collect();
            let next = self.evaluate(x)?;
            if next.value <= p.value + 1e-4 * factor * slope {
                return Ok(next);
            }
            factor *= 0.5;
        }
        Err(Error::Limit)
    }
}

/// Solve with a maximum of five curvature pairs and 48 trials per line search.
pub fn minimize<E>(
    start: &[f64],
    lo: &[f64],
    hi: &[f64],
    controls: Controls,
    sample: impl FnMut(&[f64]) -> Result<(f64, Vec<f64>), E>,
) -> Outcome<Minimum, E> {
    check_start(start)?;
    let n = start.len();
    if !valid(lo, n) || !valid(hi, n) || (0..n).any(|i| lo[i] > hi[i]) {
        return Err(Error::Input);
    }
    let bounds = Bounds { lo, hi };
    let mut objective = Objective { sample, calls: 0 };
    let mut memory = Memory::default();
    let mut point = objective.evaluate((0..n).map(|i| bounds.clamp(i, start[i])).collect())?;
    for iterations in 0..=controls.limit {
        let optimality = bounds.optimality(&point);
        if optimality <= controls.tol {
            return Ok(Minimum {
                solution: point.x,
                value: point.value,
                gradient: point.grad,
                optimality,
                iterations,
                evaluations: objective.calls,
            });
        }
        if iterations == controls.limit {
            break;
        }
        let hessian = memory.hessian(n)?;
        let direction = bounds.direction(&point, &hessian)?;
        let next = objective.search(&bounds, &point, &direction)?;
        memory.update(&point, &next)?;
        point = next;
    }
    Err(Error::Limit)
}
