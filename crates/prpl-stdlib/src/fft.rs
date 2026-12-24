//! Bounded binary64 transforms for hosted PRPL. Split channels at the API boundary.
use std::f64::consts::{PI, TAU};

/// Maximum number of complex time samples per call.
pub const LIMIT: usize = 1 << 20;
/// Public hosted transform operations.
pub const NAMES: &[&str] = &["fft", "ifft", "rfft", "irfft"];
use crate::catalog::{StdMemberSpec, std_m};
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "fft",
        "fft.fft(real: float[], imag: float[]): record",
        "Transform equal-length real and imaginary channels. Read real and imag in ascending bin order.",
    ),
    std_m(
        "ifft",
        "fft.ifft(real: float[], imag: float[]): record",
        "Invert a full spectrum. Divide both result channels by the number of bins.",
    ),
    std_m(
        "rfft",
        "fft.rfft(values: float[]): record",
        "Transform real samples. Return real and imag from DC through the last nonnegative frequency.",
    ),
    std_m(
        "irfft",
        "fft.irfft(real: float[], imag: float[], n: int): float[]",
        "Recover n real samples. Use the original length to distinguish an odd final pair from Nyquist.",
    ),
];

/// Exact call arity for both compiler and VM checks.
#[must_use]
pub fn arity(method: &str) -> Option<usize> {
    match method {
        "rfft" => Some(1),
        "fft" | "ifft" => Some(2),
        "irfft" => Some(3),
        _ => None,
    }
}

/// One frequency bin or complex sample.
#[derive(Clone, Copy, Default, Debug)]
pub struct Complex {
    /// Real component.
    pub real: f64,
    /// Imaginary component.
    pub imag: f64,
}

impl Complex {
    fn unit(angle: f64) -> Self {
        let (imag, real) = angle.sin_cos();
        Self { real, imag }
    }
    /// Mirror a frequency in a real signal.
    #[must_use]
    pub fn conjugate(self) -> Self {
        Self {
            real: self.real,
            imag: -self.imag,
        }
    }
    pub(crate) fn product(self, y: Self) -> Self {
        Self {
            real: self.real * y.real - self.imag * y.imag,
            imag: self.real * y.imag + self.imag * y.real,
        }
    }
    fn finite(self) -> bool {
        self.real.is_finite() && self.imag.is_finite()
    }
}

/// Extra complex slots needed by the two convolution buffers.
#[must_use]
pub fn scratch(n: usize) -> Option<usize> {
    match n {
        1..=LIMIT if n.is_power_of_two() => Some(0),
        1..=LIMIT => Some(2 * (2 * n - 1).next_power_of_two()),
        _ => None,
    }
}

// A validated padded width never exceeds twice LIMIT.
fn dimension(n: usize) -> f64 {
    f64::from(u32::try_from(n).expect("bounded FFT dimension"))
}

fn radix_two(data: &mut [Complex], inverse: bool) {
    let n = data.len();
    let mut reversed = 0;
    for i in 1..n {
        let mut bit = n / 2;
        while reversed & bit != 0 {
            reversed ^= bit;
            bit >>= 1;
        }
        reversed ^= bit;
        if i < reversed {
            data.swap(i, reversed);
        }
    }
    let sign = if inverse { TAU } else { -TAU };
    let mut width = 2;
    while width <= n {
        for j in 0..width / 2 {
            let twiddle = Complex::unit(sign * dimension(j) / dimension(width));
            for block in data.chunks_exact_mut(width) {
                let k = j + width / 2;
                let a = block[j];
                let b = block[k].product(twiddle);
                block[j] = Complex {
                    real: a.real + b.real,
                    imag: a.imag + b.imag,
                };
                block[k] = Complex {
                    real: a.real - b.real,
                    imag: a.imag - b.imag,
                };
            }
        }
        width *= 2;
    }
    if inverse {
        normalize(data);
    }
}

fn normalize(data: &mut [Complex]) {
    let scale = dimension(data.len());
    for z in data {
        z.real /= scale;
        z.imag /= scale;
    }
}

fn chirp(i: usize, n: usize, inverse: bool) -> Complex {
    // Reduce before conversion and widen before squaring on 32-bit hosts.
    let phase = (i as u64 * i as u64) % (2 * n as u64);
    let angle = PI * f64::from(u32::try_from(phase).expect("reduced FFT phase")) / dimension(n);
    Complex::unit(if inverse { angle } else { -angle })
}

fn bluestein(data: &mut [Complex], inverse: bool, size: usize) {
    let n = data.len();
    let mut a = vec![Complex::default(); size];
    let mut b = a.clone();
    for (i, &x) in data.iter().enumerate() {
        let w = chirp(i, n, inverse);
        a[i] = x.product(w);
        b[i] = w.conjugate();
        if i > 0 {
            b[size - i] = b[i];
        }
    }
    radix_two(&mut a, false);
    radix_two(&mut b, false);
    for (x, y) in a.iter_mut().zip(b) {
        *x = x.product(y);
    }
    radix_two(&mut a, true);
    for (i, z) in data.iter_mut().enumerate() {
        *z = a[i].product(chirp(i, n, inverse));
    }
    if inverse {
        normalize(data);
    }
}

/// Transform a private work vector. Discard its contents if validation fails.
pub fn transform(data: &mut [Complex], inverse: bool) -> bool {
    let Some(extra) = scratch(data.len()) else {
        return false;
    };
    if !data.iter().all(|z| z.finite()) {
        return false;
    }
    if extra == 0 {
        radix_two(data, inverse);
    } else {
        bluestein(data, inverse, extra / 2);
    }
    data.iter().all(|z| z.finite())
}
