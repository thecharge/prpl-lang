//! Admit work before materializing any numeric input, scratch or output.
use super::{Control, Value as V, Vm, VmFault};
use prpl_diag::{
    code,
    native::{SIGNAL_INPUT as INPUT, SIGNAL_RANGE as RANGE, SIGNAL_SECTIONS as SECTIONS},
};
use prpl_stdlib::{
    fft::LIMIT,
    signal::{self, WORK},
};

type Checked<T> = Result<T, &'static str>;

fn list(v: &V) -> Checked<&[V]> {
    match v {
        V::List(values) => Ok(values),
        V::InputList(values) => Ok(values),
        _ => Err(INPUT),
    }
}
fn number(v: &V) -> Checked<f64> {
    match v {
        V::Float(x) if x.is_finite() => Ok(*x),
        _ => Err(INPUT),
    }
}
fn numbers(items: &[V]) -> Checked<Vec<f64>> {
    items.iter().map(number).collect()
}
fn floats(values: impl IntoIterator<Item = f64>) -> V {
    V::List(values.into_iter().map(V::Float).collect())
}
fn rows<const N: usize>(items: &[V]) -> Checked<Vec<[f64; N]>> {
    items
        .iter()
        .map(|row| {
            let cells = list(row)?;
            if cells.len() != N {
                return Err(SECTIONS);
            }
            let mut result = [0.0; N];
            for (x, v) in result.iter_mut().zip(cells) {
                *x = number(v)?;
            }
            Ok(result)
        })
        .collect::<Checked<_>>()
        .map_err(|_| SECTIONS)
}

fn filter(args: &[V]) -> Checked<V> {
    let sections = rows::<6>(list(&args[0])?)?;
    let mut samples = numbers(list(&args[1])?)?;
    let mut state = rows::<2>(list(&args[2])?)?;
    if sections.iter().any(|b| b[3].to_bits() != 1.0f64.to_bits()) {
        return Err(SECTIONS);
    }
    if !signal::filter(&mut samples, &sections, &mut state) {
        return Err(RANGE);
    }
    let delays = V::List(state.into_iter().map(floats).collect());
    Ok(V::Record(
        [("values".into(), floats(samples)), ("state".into(), delays)]
            .into_iter()
            .collect(),
    ))
}

fn plan(op: &str, args: &[V]) -> Checked<usize> {
    let n = list(&args[0])?.len();
    if n > LIMIT {
        return Err(INPUT);
    }
    if op == "find_peaks" {
        return Ok(n + n / 2);
    }
    let m = list(&args[1])?.len();
    if m > LIMIT {
        return Err(INPUT);
    }
    if op == "sosfilt" {
        if !(1..=1024).contains(&n) || list(&args[2])?.len() != n || m > WORK / n {
            return Err(SECTIONS);
        }
        return Ok(2 * m + 12 * n);
    }
    let (V::Text(mode) | V::JsonText(mode)) = &args[2] else {
        return Err(INPUT);
    };
    let (_, count) = signal::interval(n, m, mode).ok_or(INPUT)?;
    if op == "fftconvolve" {
        return Ok(n + m + count + 4 * (n + m - 1).next_power_of_two());
    }
    if n > WORK / m {
        return Err(INPUT);
    }
    Ok(n + m + count)
}

fn calculate(op: &str, args: &[V]) -> Checked<V> {
    if op == "sosfilt" {
        return filter(args);
    }
    let a = numbers(list(&args[0])?)?;
    if op == "find_peaks" {
        let peaks = signal::peaks(&a)
            .into_iter()
            .map(|i| V::Int(i64::try_from(i).expect("bounded signal index")));
        return Ok(V::List(peaks.collect()));
    }
    let b = numbers(list(&args[1])?)?;
    let (V::Text(mode) | V::JsonText(mode)) = &args[2] else {
        return Err(INPUT);
    };
    let interval = signal::interval(a.len(), b.len(), mode).ok_or(INPUT)?;
    let result = if op == "fftconvolve" {
        signal::convolve(&a, &b, interval).ok_or(RANGE)?
    } else {
        signal::direct(&a, &b, interval, op == "correlate").ok_or(INPUT)?
    };
    if result.iter().any(|x| !x.is_finite()) {
        return Err(RANGE);
    }
    Ok(floats(result))
}

pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let fault = |msg| {
        let code = if msg == RANGE { code::F002 } else { code::F009 };
        Control::Fault(VmFault::new(code, line, msg))
    };
    if signal::arity(op) != Some(args.len()) {
        return Err(fault(INPUT));
    }
    let count = plan(op, args).map_err(fault)?;
    vm.charge_alloc(128 + 8 * count as u64, line)?;
    calculate(op, args).map_err(fault)
}
