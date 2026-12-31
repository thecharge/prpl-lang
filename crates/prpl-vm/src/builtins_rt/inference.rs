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
fn extract_f64_list(v: &V) -> Vec<f64> {
    crate::eval::extract_floats(Some(v))
}

fn extract_i64_list(v: &V) -> Vec<i64> {
    let items: &[V] = match v {
        V::List(xs) => xs,
        V::InputList(xs) => xs,
        _ => return Vec::new(),
    };
    items
        .iter()
        .map(|item| crate::eval::as_i64(Some(item)))
        .collect()
}

fn compute_wave1(op: &str, args: &[V]) -> Option<V> {
    match op {
        "welford" => {
            let xs = extract_f64_list(&args[0]);
            let (count, mean, var, stddev) = inference::welford(&xs);
            let mut rec = indexmap::IndexMap::new();
            rec.insert("count".to_owned(), V::Int(count));
            rec.insert("mean".to_owned(), V::Float(mean));
            rec.insert("variance".to_owned(), V::Float(var));
            rec.insert("stddev".to_owned(), V::Float(stddev));
            Some(V::Record(rec))
        }
        "mahalanobis_diag" => {
            let x = extract_f64_list(&args[0]);
            let mean = extract_f64_list(&args[1]);
            let var = extract_f64_list(&args[2]);
            Some(V::Float(inference::mahalanobis_diag(&x, &mean, &var)))
        }
        "centered_cos_i8" => {
            let a = extract_i64_list(&args[0]);
            let b = extract_i64_list(&args[1]);
            let mean = extract_i64_list(&args[2]);
            Some(V::Float(inference::centered_cos_i8(&a, &b, &mean)))
        }
        _ => None,
    }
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
    if let Some(res) = compute_wave1(op, args) {
        return Ok(res);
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
