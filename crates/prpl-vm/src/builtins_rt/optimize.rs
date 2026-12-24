//! Validate optimizer inputs and bridge owned parameters across PRPL calls.
use super::grid::{integer, invalid, range};
use super::{Control, Value as V, Vm};
use prpl_diag::native;
use prpl_stdlib::optimize::{self, Controls, Error, Fit};

fn fault(error: Error<Control>, line: usize) -> Control {
    match error {
        Error::Callback(c) => c,
        Error::Input => invalid(line, native::OPTIMIZE_INPUT),
        Error::Bracket => invalid(line, native::OPTIMIZE_BRACKET),
        Error::Value => range(line, native::OPTIMIZE_VALUE),
        Error::Limit => range(line, native::OPTIMIZE_LIMIT),
    }
}
fn number(v: &V) -> Option<f64> {
    match v {
        V::Float(x) if x.is_finite() => Some(*x),
        _ => None,
    }
}
fn read(v: &V, max: usize) -> Option<Vec<f64>> {
    let values: &[V] = match v {
        V::List(l) => l,
        V::InputList(l) => l,
        _ => return None,
    };
    if values.is_empty() || values.len() > max {
        return None;
    }
    values.iter().map(number).collect()
}
fn vector(x: &[f64]) -> V {
    V::List(x.iter().copied().map(V::Float).collect())
}
fn record<const N: usize>(pairs: [(&str, V); N]) -> V {
    V::Record(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}
fn fit(result: &Fit, scale: usize) -> V {
    record([
        ("solution", vector(&result.solution)),
        ("residuals", vector(&result.residuals)),
        ("cost", V::Float(result.cost)),
        ("optimality", V::Float(result.optimality)),
        ("iterations", integer(result.iterations)),
        ("evaluations", integer(scale * result.evaluations)),
    ])
}
struct Calls<'a, 'b> {
    vm: &'a mut Vm<'b>,
    args: &'a [V],
    line: usize,
}
impl Calls<'_, '_> {
    fn input(&self) -> Control {
        fault(Error::Input, self.line)
    }
    fn invalid(&self) -> Control {
        fault(Error::Value, self.line)
    }
    fn scalar(&mut self, values: Vec<V>) -> Result<f64, Control> {
        let answer = self
            .vm
            .invoke_value(self.args[0].clone(), values, self.line)?;
        number(&answer).ok_or_else(|| self.invalid())
    }
    fn residuals(&mut self, index: usize, x: &[f64]) -> Result<Vec<f64>, Control> {
        let answer = self
            .vm
            .invoke_value(self.args[index].clone(), vec![vector(x)], self.line)?;
        read(&answer, 256).ok_or_else(|| self.invalid())
    }
    fn bracket(&mut self, c: Controls) -> Result<V, Control> {
        let a = number(&self.args[1]).ok_or_else(|| self.input())?;
        let b = number(&self.args[2]).ok_or_else(|| self.input())?;
        let r = optimize::brentq(a, b, c, |x| self.scalar(vec![V::Float(x)]))
            .map_err(|e| fault(e, self.line))?;
        Ok(record([
            ("root", V::Float(r.root)),
            ("value", V::Float(r.value)),
            ("iterations", integer(r.iterations)),
            ("evaluations", integer(r.evaluations)),
        ]))
    }
    fn minimum(&mut self, c: Controls, x: &[f64]) -> Result<V, Control> {
        let lo = read(&self.args[3], 32).ok_or_else(|| self.input())?;
        let hi = read(&self.args[4], 32).ok_or_else(|| self.input())?;
        let r = optimize::minimize(x, &lo, &hi, c, |p| {
            Ok((self.scalar(vec![vector(p)])?, self.residuals(1, p)?))
        })
        .map_err(|e| fault(e, self.line))?;
        Ok(record([
            ("solution", vector(&r.solution)),
            ("value", V::Float(r.value)),
            ("gradient", vector(&r.gradient)),
            ("optimality", V::Float(r.optimality)),
            ("iterations", integer(r.iterations)),
            ("evaluations", integer(r.evaluations)),
        ]))
    }
    fn curve(&mut self, c: Controls, start: &[f64]) -> Result<V, Control> {
        let x = read(&self.args[1], 256).ok_or_else(|| self.input())?;
        let y = read(&self.args[2], 256).ok_or_else(|| self.input())?;
        if x.len() != y.len() {
            return Err(self.input());
        }
        let result = optimize::least_squares(start, false, c, |p| {
            x.iter()
                .zip(&y)
                .map(|(&t, v)| self.scalar(vec![V::Float(t), vector(p)]).map(|f| f - v))
                .collect()
        })
        .map_err(|e| fault(e, self.line))?;
        Ok(fit(&result, x.len()))
    }
}

fn controls(op: &str, args: &[V]) -> Option<Controls> {
    let n = match op {
        "brentq" => 5,
        "minimize" => 7,
        "curve_fit" => 6,
        "root" | "least_squares" => 4,
        _ => return None,
    };
    if args.len() != n {
        return None;
    }
    let V::Int(limit) = args[n - 1] else {
        return None;
    };
    Controls::new(number(&args[n - 2])?, usize::try_from(limit).ok()?)
}

pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let c = controls(op, args).ok_or_else(|| fault(Error::Input, line))?;
    let mut calls = Calls { vm, args, line };
    if op == "brentq" {
        return calls.bracket(c);
    }
    let i = match op {
        "curve_fit" => 3,
        "minimize" => 2,
        _ => 1,
    };
    let x = read(&args[i], 32).ok_or_else(|| calls.input())?;
    let n = x.len();
    let space = if op == "minimize" {
        2 * n * n + 28 * n
    } else {
        2 * n * n + 256 * (n + 6) + 4 * n
    };
    calls.vm.charge_alloc(128 + 8 * space as u64, line)?;
    match op {
        "minimize" => calls.minimum(c, &x),
        "curve_fit" => calls.curve(c, &x),
        _ => optimize::least_squares(&x, op == "root", c, |p| calls.residuals(0, p))
            .map(|r| fit(&r, 1))
            .map_err(|e| fault(e, line)),
    }
}
