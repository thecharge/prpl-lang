//! Hosted statistical tests on a private copy of each sample.
use super::{Control, Value as V, Vm, VmFault};
use prpl_diag::{code, native};
use prpl_stdlib::inference::{self, Error};

fn number(value: &V) -> Result<f64, Error> {
    match value {
        V::Float(x) if x.is_finite() => Ok(*x),
        _ => Err(Error::Input),
    }
}
fn values(value: &V) -> Result<&[V], Error> {
    let items: &[V] = match value {
        V::List(v) => v,
        V::InputList(v) => v,
        _ => return Err(Error::Input),
    };
    if !(2..=1 << 20).contains(&items.len()) {
        return Err(Error::Input);
    }
    Ok(items)
}
fn samples(v: &V) -> Result<Vec<f64>, Error> {
    values(v)?.iter().map(number).collect()
}
fn compute(op: &str, args: &[V]) -> Result<V, Error> {
    if op == "normal_cdf" {
        return inference::normal_cdf(number(&args[0])?).map(V::Float);
    }
    let mut x = samples(&args[0])?;
    if op == "zscore" {
        return Ok(V::List(
            inference::zscore(x)?.into_iter().map(V::Float).collect(),
        ));
    }
    let estimate = inference::compare(op, &mut x, &mut samples(&args[1])?)?;
    let fields = estimate
        .fields
        .into_iter()
        .map(|(name, v)| (name.to_owned(), V::Float(v)))
        .chain(std::iter::once((
            "iterations".to_owned(),
            V::Int(i64::from(estimate.iterations)),
        )))
        .collect();
    Ok(V::Record(fields))
}
pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let fault = |error| {
        let (code, message) = match error {
            Error::Input => (code::F009, native::SAMPLE_INPUT),
            Error::Constant => (code::F002, native::SAMPLE_CONSTANT),
            Error::Range => (code::F002, native::SAMPLE_RANGE),
            Error::Convergence => (code::F002, native::SAMPLE_CONVERGENCE),
        };
        Control::Fault(VmFault::new(code, line, message))
    };
    if inference::arity(op) != Some(args.len()) {
        return Err(fault(Error::Input));
    }
    if op != "normal_cdf" {
        let mut bytes = 128;
        for arg in args {
            bytes += 8 * values(arg).map_err(fault)?.len() as u64;
        }
        vm.charge_alloc(bytes, line)?;
    }
    compute(op, args).map_err(fault)
}
