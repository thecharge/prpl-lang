//! Bridge scalar PRPL callbacks to bounded quadrature and initial value problems.
use super::grid::{integer, invalid, range};
use super::{Control, Value as V, Vm};
use prpl_diag::native;
use prpl_stdlib::integrate::{self, Domain, Error};

fn number(v: &V) -> Option<f64> {
    if let V::Float(x) = v { Some(*x) } else { None }
}
fn list(values: Vec<f64>) -> V {
    V::List(values.into_iter().map(V::Float).collect())
}
fn record<const N: usize>(pairs: [(&str, V); N]) -> V {
    V::Record(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}
fn controls(args: &[V], quad: bool) -> Option<(Domain, usize)> {
    if args.len() != if quad { 5 } else { 6 } {
        return None;
    }
    let V::Int(n) = args.last()? else {
        return None;
    };
    let limit = usize::try_from(*n).ok()?;
    let domain = Domain::new(
        number(&args[1])?,
        number(&args[2])?,
        number(&args[args.len() - 2])?,
        limit,
    )?;
    Some((domain, limit))
}

pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let fail = |error| match error {
        Error::Callback(control) => control,
        Error::Input => invalid(line, native::INTEGRATE_INPUT),
        Error::Range => range(line, native::INTEGRATE_RANGE),
        Error::Limit => range(line, native::INTEGRATE_LIMIT),
    };
    let quad = op == "quad";
    let (domain, limit) = controls(args, quad).ok_or_else(|| fail(Error::Input))?;
    let size = if quad { 32 * limit } else { 16 * (limit + 1) };
    vm.charge_alloc(128 + size as u64, line)?;
    let mut sample = |values| {
        let result = vm.invoke_value(args[0].clone(), values, line)?;
        number(&result).ok_or_else(|| fail(Error::Range))
    };
    if quad {
        let r = integrate::quad(domain, |x| sample(vec![V::Float(x)])).map_err(fail)?;
        let calls = (30 * r.intervals).saturating_sub(15);
        return Ok(record([
            ("value", V::Float(r.value)),
            ("error", V::Float(r.error)),
            ("intervals", integer(r.intervals)),
            ("evaluations", integer(calls)),
        ]));
    }
    let initial = number(&args[3]).ok_or_else(|| fail(Error::Input))?;
    let r = integrate::solve_ivp(domain, initial, |t, y| {
        sample(vec![V::Float(t), V::Float(y)])
    })
    .map_err(fail)?;
    Ok(record([
        ("steps", integer(r.times.len() - 1)),
        ("times", list(r.times)),
        ("values", list(r.values)),
        ("attempts", integer(r.attempts)),
        ("evaluations", integer(7 * r.attempts)),
    ]))
}
