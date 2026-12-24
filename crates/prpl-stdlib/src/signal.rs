//! Hosted real signal operations. Only the FFT variant pads its inputs.
use crate::catalog::{StdMemberSpec, std_m};
use crate::fft::{Complex, LIMIT, transform};

/// Standard method names for native code generation.
pub const NAMES: &[&str] = &[
    "convolve",
    "fftconvolve",
    "correlate",
    "sosfilt",
    "find_peaks",
];
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "convolve",
        "signal.convolve(x: float[], kernel: float[], mode: text): float[]",
        "Sum products directly. Choose full, same as the first input, or valid overlap.",
    ),
    std_m(
        "fftconvolve",
        "signal.fftconvolve(x: float[], kernel: float[], mode: text): float[]",
        "Use zero-padded Fourier transforms for linear convolution in full, same or valid mode.",
    ),
    std_m(
        "correlate",
        "signal.correlate(x: float[], y: float[], mode: text): float[]",
        "Reverse the second series before convolution. Full output starts at lag one minus its length.",
    ),
    std_m(
        "sosfilt",
        "signal.sosfilt(sos: float[][], x: float[], state: float[][]): record",
        "Provide six coefficients with a0 equal to one and two delays per section. Carry state into the next call and read values.",
    ),
    std_m(
        "find_peaks",
        "signal.find_peaks(x: float[]): int[]",
        "Locate interior maxima. Flat peaks use their middle index rounded down.",
    ),
];

/// Exact call arity.
#[must_use]
pub fn arity(method: &str) -> Option<usize> {
    match method {
        "find_peaks" => Some(1),
        "convolve" | "fftconvolve" | "correlate" | "sosfilt" => Some(3),
        _ => None,
    }
}

/// Maximum products or section updates per direct call.
pub const WORK: usize = 1 << 26;

/// Position and count of the requested interval in a linear convolution.
#[must_use]
pub fn interval(n: usize, m: usize, mode: &str) -> Option<(usize, usize)> {
    if n == 0 || m == 0 || n > LIMIT || m > LIMIT || n + m - 1 > LIMIT {
        return None;
    }
    match mode {
        "full" => Some((0, n + m - 1)),
        "same" => Some(((m - 1) / 2, n)),
        "valid" => Some((n.min(m) - 1, n.abs_diff(m) + 1)),
        _ => None,
    }
}

/// Direct dot products in increasing input order. The caller validates the interval.
#[must_use]
pub fn direct(
    a: &[f64],
    b: &[f64],
    (start, count): (usize, usize),
    correlate: bool,
) -> Option<Vec<f64>> {
    let (_, full) = interval(a.len(), b.len(), "full")?;
    if start.checked_add(count)? > full || a.len() > WORK / b.len() {
        return None;
    }
    Some(
        (start..start + count)
            .map(|k| {
                let low = (k + 1).saturating_sub(b.len());
                let high = (k + 1).min(a.len());
                (low..high).fold(0.0, |sum, i| {
                    let j = if correlate {
                        b.len() - 1 - (k - i)
                    } else {
                        k - i
                    };
                    sum + a[i] * b[j]
                })
            })
            .collect(),
    )
}

/// Return the requested interval after linear convolution using a dyadic work size.
#[must_use]
pub fn convolve(a: &[f64], b: &[f64], (start, count): (usize, usize)) -> Option<Vec<f64>> {
    let (_, full) = interval(a.len(), b.len(), "full")?;
    if start.checked_add(count)? > full {
        return None;
    }
    let padded_len = full.next_power_of_two();
    let padded = |input: &[f64]| {
        let mut values = vec![Complex::default(); padded_len];
        for (z, x) in values.iter_mut().zip(input) {
            z.real = *x;
        }
        values
    };
    let mut left = padded(a);
    let mut right = padded(b);
    if !transform(&mut left, false) || !transform(&mut right, false) {
        return None;
    }
    for (z, w) in left.iter_mut().zip(right) {
        *z = z.product(w);
    }
    if !transform(&mut left, true) {
        return None;
    }
    Some(left[start..start + count].iter().map(|z| z.real).collect())
}

/// Return strictly interior peaks. Adjacent equal measurements form one plateau.
#[must_use]
pub fn peaks(samples: &[f64]) -> Vec<usize> {
    let mut i = 1;
    let mut result = Vec::new();
    while i + 1 < samples.len() {
        let first = i;
        while i + 1 < samples.len()
            && samples[i + 1].partial_cmp(&samples[first]) == Some(std::cmp::Ordering::Equal)
        {
            i += 1;
        }
        if i + 1 < samples.len()
            && samples[first - 1] < samples[first]
            && samples[i + 1] < samples[first]
        {
            result.push(first + (i - first) / 2);
        }
        i += 1;
    }
    result
}

/// Apply a transposed direct form II cascade to private samples and delays.
pub fn filter(samples: &mut [f64], sections: &[[f64; 6]], delays: &mut [[f64; 2]]) -> bool {
    if sections.len() != delays.len() {
        return false;
    }
    for (b, z) in sections.iter().zip(delays) {
        if b[3].to_bits() != 1.0f64.to_bits() {
            return false;
        }
        for sample in samples.iter_mut() {
            let input = *sample;
            let y = b[0] * input + z[0];
            z[0] = b[1] * input - b[4] * y + z[1];
            z[1] = b[2] * input - b[5] * y;
            if !y.is_finite() || !z[0].is_finite() || !z[1].is_finite() {
                return false;
            }
            *sample = y;
        }
    }
    true
}
