//! Interpolation with scalar and batched queries.
use super::{Control, Value as V, Vm, VmFault};
use prpl_diag::{code, native};
use prpl_stdlib::interpolate::{Curve, Error};

fn number(v: &V) -> Result<f64, Error> {
    match v {
        V::Float(x) if x.is_finite() => Ok(*x),
        _ => Err(Error::Input),
    }
}
fn list(v: &V) -> Result<&[V], Error> {
    let items: &[V] = match v {
        V::List(a) => a,
        V::InputList(a) => a,
        _ => return Err(Error::Input),
    };
    if items.len() > 1 << 20 {
        return Err(Error::Input);
    }
    Ok(items)
}
fn data(v: &V) -> Result<Vec<f64>, Error> {
    list(v)?.iter().map(number).collect()
}
fn compute(args: &[V], cubic: bool) -> Result<V, Error> {
    let x = data(&args[0])?;
    let y = data(&args[1])?;
    let curve = Curve::new(&x, &y, cubic)?;
    if let V::Float(q) = args[2] {
        return curve.at(q).map(V::Float);
    }
    let queries = list(&args[2])?;
    queries
        .iter()
        .map(|q| curve.at(number(q)?).map(V::Float))
        .collect::<Result<_, _>>()
        .map(V::List)
}
pub(super) fn call(vm: &mut Vm<'_>, method: &str, args: &[V], line: usize) -> Result<V, Control> {
    let fault = |e| {
        let (code, message) = match e {
            Error::Input => (code::F009, native::CURVE_INPUT),
            Error::Domain => (code::F009, native::CURVE_DOMAIN),
            Error::Range => (code::F002, native::CURVE_RANGE),
        };
        Control::Fault(VmFault::new(code, line, message))
    };
    if args.len() != 3 {
        return Err(fault(Error::Input));
    }
    let n = list(&args[0]).map_err(fault)?.len();
    if n < 2 || list(&args[1]).map_err(fault)?.len() != n {
        return Err(fault(Error::Input));
    }
    let count = if matches!(args[2], V::Float(_)) {
        1
    } else {
        list(&args[2]).map_err(fault)?.len()
    };
    let cubic = method == "pchip";
    let size = n * (2 + usize::from(cubic)) + count;
    vm.charge_alloc(128 + 8 * size as u64, line)?;
    compute(args, cubic).map_err(fault)
}
