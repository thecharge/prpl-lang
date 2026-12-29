# `std/fft`

Complex and real Fast Fourier Transforms (`fft`, `ifft`, `rfft`, `irfft`).

## When to use

Use `std/fft` for spectrum analysis, filtering, and periodic signal processing.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `fft` | `fft.fft(...)` | Standard `std/fft` member `fft`. |
| `ifft` | `fft.ifft(...)` | Standard `std/fft` member `ifft`. |
| `rfft` | `fft.rfft(...)` | Standard `std/fft` member `rfft`. |
| `irfft` | `fft.irfft(...)` | Standard `std/fft` member `irfft`. |

## Errors, faults, and complexity

- **Errors and faults:** Empty inputs or mismatched real/imag lengths return `ValidationError`.
- **Complexity:** Transforms run in `O(n log n)` time.

## Runnable example

```prpl
use `std/fft`
let signal = [3.0, 1.0, 3.0, 1.0]
let bins = fft.rfft(signal)
let back = fft.irfft(bins.real, bins.imag, signal.len)
assert(bins.real[0] == 8.0 && back[0] == 3.0, `rfft and irfft invert cleanly`)
print(bins.real)
```

Back to [Standard Library Index](index.md).
