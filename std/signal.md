# `std/signal`

1D convolution, FFT convolution, cross-correlation, SOS IIR filtering, and peak detection.

## When to use

Use `std/signal` for digital signal processing and sensor peak analysis.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `convolve` | `signal.convolve(...)` | Standard `std/signal` member `convolve`. |
| `fftconvolve` | `signal.fftconvolve(...)` | Standard `std/signal` member `fftconvolve`. |
| `correlate` | `signal.correlate(...)` | Standard `std/signal` member `correlate`. |
| `sosfilt` | `signal.sosfilt(...)` | Standard `std/signal` member `sosfilt`. |
| `find_peaks` | `signal.find_peaks(...)` | Standard `std/signal` member `find_peaks`. |

## Errors, faults, and complexity

- **Errors and faults:** Empty inputs or invalid filter coefficients return `ValidationError`.
- **Complexity:** Direct convolution is `O(n * m)`. `fftconvolve` runs in `O(n log n)`.

## Runnable example

```prpl
use `std/signal`
let out = signal.convolve([1.0, 2.0, 3.0], [1.0, 1.0], `full`)
assert(out == [1.0, 3.0, 5.0, 3.0], `full convolution matches exact sums`)
print(out)
```

Back to [Standard Library Index](index.md).
