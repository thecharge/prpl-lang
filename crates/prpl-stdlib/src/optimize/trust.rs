//! Damped Gauss-Newton steps inside an adaptive trust region.
use super::{Controls, Error, Outcome, check_start, dot, finite, matvec, norm, solve, valid};

/// A fitted model or a simultaneous root.
pub struct Fit {
    /// Final parameters.
    pub solution: Vec<f64>,
    /// Signed residuals at the solution.
    pub residuals: Vec<f64>,
    /// Half the squared residual length.
    pub cost: f64,
    /// Maximum absolute gradient or residual for a root.
    pub optimality: f64,
    /// Trial steps including rejections.
    pub iterations: usize,
    /// Residual vector evaluations.
    pub evaluations: usize,
}

fn max_abs(x: &[f64]) -> f64 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

struct Problem<F> {
    sample: F,
    rows: usize,
    calls: usize,
}

impl<E, F: FnMut(&[f64]) -> Result<Vec<f64>, E>> Problem<F> {
    fn eval(&mut self, x: &[f64]) -> Outcome<Vec<f64>, E> {
        if !valid(x, x.len()) {
            return Err(Error::Value);
        }
        let r = (self.sample)(x).map_err(Error::Callback)?;
        self.calls += 1;
        if self.rows == 0 {
            self.rows = r.len();
        }
        if !(1..=256).contains(&self.rows) || !valid(&r, self.rows) {
            return Err(Error::Value);
        }
        Ok(r)
    }

    fn columns(&mut self, x: &[f64]) -> Outcome<Vec<Vec<f64>>, E> {
        let mut trial = x.to_vec();
        let mut jac = Vec::with_capacity(x.len());
        for (i, &base) in x.iter().enumerate() {
            let h = base.abs().max(1.0) / 131_072.0;
            trial[i] = base + h;
            let mut col = self.eval(&trial)?;
            trial[i] = base - h;
            let minus = self.eval(&trial)?;
            trial[i] = base;
            for (p, m) in col.iter_mut().zip(minus) {
                *p = finite((*p - m) / (2.0 * h))?;
            }
            jac.push(col);
        }
        Ok(jac)
    }

    fn model(&mut self, x: &[f64], r: &[f64]) -> Outcome<Model, E> {
        let jac = self.columns(x)?;
        let mut gradient = Vec::with_capacity(x.len());
        let mut normal = Vec::with_capacity(x.len() * x.len());
        for col in &jac {
            gradient.push(finite(dot(col, r))?);
            for other in &jac {
                normal.push(finite(dot(col, other))?);
            }
        }
        Ok(Model { gradient, normal })
    }
}

struct Model {
    gradient: Vec<f64>,
    normal: Vec<f64>,
}
impl Model {
    fn step<E>(&self, radius: f64) -> Outcome<Vec<f64>, E> {
        let n = self.gradient.len();
        let mut damping = 0.0;
        let scale = max_abs(&self.normal).max(f64::MIN_POSITIVE);
        for _ in 0..64 {
            let mut a = self.normal.clone();
            for i in 0..n {
                a[i * n + i] += damping;
            }
            let rhs = self.gradient.iter().map(|g| -g).collect();
            if let Some(step) = solve(a, rhs)
                && norm(&step)? <= radius
            {
                return Ok(step);
            }
            damping = if damping == 0.0 {
                (scale * 1e-12).max(f64::MIN_POSITIVE)
            } else {
                damping * 4.0
            };
        }
        Err(Error::Limit)
    }

    fn predicted<E>(&self, step: &[f64]) -> Outcome<f64, E> {
        let linear = dot(step, &self.gradient);
        let quadratic = dot(step, &matvec(&self.normal, step));
        finite(-linear - 0.5 * quadratic)
    }
}

struct State {
    x: Vec<f64>,
    r: Vec<f64>,
    cost: f64,
    radius: f64,
}

impl State {
    fn trial<E, F: FnMut(&[f64]) -> Result<Vec<f64>, E>>(
        &mut self,
        model: &Model,
        problem: &mut Problem<F>,
    ) -> Outcome<bool, E> {
        let step = model.step(self.radius)?;
        let predicted = model.predicted(&step)?;
        if predicted <= 0.0 {
            return Err(Error::Limit);
        }
        let candidate: Vec<_> = self.x.iter().zip(&step).map(|(x, s)| x + s).collect();
        let r = problem.eval(&candidate)?;
        let cost = finite(0.5 * dot(&r, &r))?;
        let ratio = finite((self.cost - cost) / predicted)?;
        if ratio < 0.25 {
            self.radius *= 0.25;
        } else if ratio > 0.75 && norm(&step)? >= 0.5 * self.radius {
            self.radius *= 2.0;
        }
        if ratio > 1e-4 {
            self.x = candidate;
            self.r = r;
            self.cost = cost;
            return Ok(true);
        }
        Ok(false)
    }
}

/// Minimize squared residuals. In root mode stop only on a small residual.
pub fn least_squares<E>(
    start: &[f64],
    root: bool,
    controls: Controls,
    sample: impl FnMut(&[f64]) -> Result<Vec<f64>, E>,
) -> Outcome<Fit, E> {
    check_start(start)?;
    let mut problem = Problem {
        sample,
        rows: if root { start.len() } else { 0 },
        calls: 0,
    };
    let r = problem.eval(start)?;
    let cost = finite(0.5 * dot(&r, &r))?;
    let mut state = State {
        x: start.to_vec(),
        r,
        cost,
        radius: 1.0,
    };
    let mut iterations = 0;
    loop {
        let model = problem.model(&state.x, &state.r)?;
        let optimality = if root {
            max_abs(&state.r)
        } else {
            max_abs(&model.gradient)
        };
        if optimality <= controls.tol {
            return Ok(Fit {
                solution: state.x,
                residuals: state.r,
                cost: state.cost,
                optimality,
                iterations,
                evaluations: problem.calls,
            });
        }
        loop {
            if iterations == controls.limit {
                return Err(Error::Limit);
            }
            iterations += 1;
            if state.trial(&model, &mut problem)? {
                break;
            }
        }
    }
}
