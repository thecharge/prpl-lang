//! Validate and charge split channels before transforming a private buffer.
use super::{Control, Value as V, Vm, VmFault};
use prpl_diag::{code, native};
use prpl_stdlib::fft::{self, Complex};

fn list(value: &V) -> Option<&[V]> {
    match value {
        V::List(values) => Some(values),
        V::InputList(values) => Some(values),
        _ => None,
    }
}

fn read(value: &V) -> Option<f64> {
    match value {
        V::Float(number) if number.is_finite() => Some(*number),
        _ => None,
    }
}

fn populate(data: &mut [Complex], real: &[V], imag: Option<&[V]>, half: bool) -> Option<()> {
    let n = data.len();
    let bins = if half { n / 2 + 1 } else { n };
    if real.len() != bins || imag.is_some_and(|v| v.len() != bins) {
        return None;
    }
    for i in 0..bins {
        let re = read(&real[i])?;
        let im = if let Some(channel) = imag {
            read(&channel[i])?
        } else {
            0.0
        };
        if half && (i == 0 || 2 * i == n) && im != 0.0 {
            return None;
        }
        data[i] = Complex { real: re, imag: im };
    }
    for i in bins..n {
        data[i] = data[n - i].conjugate();
    }
    Some(())
}

fn output(data: &[Complex], op: &str) -> V {
    let bins = if op == "rfft" {
        data.len() / 2 + 1
    } else {
        data.len()
    };
    let real = V::List(data[..bins].iter().map(|z| V::Float(z.real)).collect());
    if op == "irfft" {
        return real;
    }
    let imag = V::List(
        data[..bins]
            .iter()
            .enumerate()
            .map(|(i, z)| {
                let endpoint = op == "rfft" && (i == 0 || 2 * i == data.len());
                V::Float(if endpoint { 0.0 } else { z.imag })
            })
            .collect(),
    );
    V::Record(
        [("real".into(), real), ("imag".into(), imag)]
            .into_iter()
            .collect(),
    )
}

pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let bad = || Control::Fault(VmFault::new(code::F009, line, native::FFT_INPUT));
    if fft::arity(op) != Some(args.len()) {
        return Err(bad());
    }
    let real = list(&args[0]).ok_or_else(bad)?;
    let imag = if op == "rfft" {
        None
    } else {
        Some(list(&args[1]).ok_or_else(bad)?)
    };
    let n = match args.get(2) {
        Some(V::Int(value)) => usize::try_from(*value).map_err(|_| bad())?,
        None => real.len(),
        _ => return Err(bad()),
    };
    let scratch = fft::scratch(n).ok_or_else(bad)?;
    let outputs = if op == "irfft" {
        n
    } else if op == "rfft" {
        2 * (n / 2 + 1)
    } else {
        2 * n
    };
    vm.charge_alloc(128 + (n + scratch) as u64 * 16 + outputs as u64 * 8, line)?;
    let mut data = vec![Complex::default(); n];
    populate(&mut data, real, imag, op == "irfft").ok_or_else(bad)?;
    if !fft::transform(&mut data, matches!(op, "ifft" | "irfft")) {
        return Err(Control::Fault(VmFault::new(
            code::F002,
            line,
            native::FFT_RANGE,
        )));
    }
    Ok(output(&data, op))
}
