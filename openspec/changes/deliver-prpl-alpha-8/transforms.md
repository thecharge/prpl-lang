# Fourier transform acceptance

## Frozen bounds before implementation

Use dimensionless binary64 vectors of lengths 1 through 1,048,576. Pack complex values as equal-length real and imaginary arrays.
The unscaled forward transform uses a negative angle. Divide the positive-angle inverse by the original length.
Real forward results contain floor(n/2)+1 bins. The inverse needs n to distinguish odd lengths.
Reject an imaginary DC component or an imaginary Nyquist component for even n. Reject nonfinite input or output.

For inputs of magnitude at most 10,000, check each component against direct complex summation and NumPy.
Allow absolute error 2e-10 times max(1, input one-norm), plus relative error 2e-12.
Round trips must stay within 2e-10 times max(1, peak magnitude).
Use relative error 2e-10 or absolute error 1e-10 for Parseval energy.
For the household profile keep maximum error below 0.000001 watt after retaining all bins.
Keep DC separate. Count conjugate pairs twice except DC and the even Nyquist bin.

Use an in-place radix-two transform for powers of two. Use a chirp convolution for other lengths.
Bound its padded length by the next power of two covering 2n−1. Use two padded complex vectors plus the original vector.
Account for outputs separately. This route uses the existing host math library and adds no third-party dependency.
These checks cover CPU execution. Track planning reuse, SIMD and physical accelerators separately.

## Local results for 24.10 to 24.13

The [Rust implementation](../../../crates/prpl-stdlib/src/fft.rs) and [C implementation](../../../crates/prpl-backend-c11/c_src/std_fft.c) use the same length and endpoint rules.
The [lesson](../../../tests/language/modules/fft.prpl) separates the DC and alternating parts before recovering the original readings.
The [numerical fixture](../../../tests/language/fft.prpl) has SHA-256 `1d452ef927130afdb18bf720a66bbc44023ca1efc61fa148fc5af64b06a09780`.
The CLI had SHA-256 `4917ca0255f17602c7e50f27f001ca5c0fd5477f2b9194e465c6c3090d585e8c`.

Run [the three tests](../../../tests/hooks/test_fft.py) with NumPy 2.2.6. Pass the CLI as the first argument.
All passed on the VM, C11, optimized C11 and LLVM. GCC also ran the numerical fixture under ASan and UBSan.
Lengths were 1, 2, 3, 4, 5, 6, 9, 16, 29, 64, 97, 257, 1024 and 1440.
Compare complex and real spectra to NumPy and check both round trips. Direct complex summation also covered lengths through 257.
The [Chromium test](../../../web/test_fft.mjs) compared every bin against direct summation for all 14 lengths.
Both suites rejected 12 invalid calls and then recovered. Separate impulses verified the original five-point and four-point cases.

## Planning and reuse for 24.42

The [fourth test](../../../tests/hooks/test_fft.py) compiles [the probe](../../../tests/hooks/fft_plan.c) with GCC.
Use `-O3 -ffp-contract=off -fno-tree-vectorize -fno-inline` with and without `-DPRPL_FFT_COMPARE_AVX2`.
The opt-in build checks CPU and OS state. Disassembly found `vmulpd` and `vaddsubpd` in `pv_fft_stage_avx2`.
Each plan processed three different sequences against direct DFT after poisoning scratch memory.
Measure 51 runs of setup, reuse and fresh execution, then seven direct runs. Times below are local means in nanoseconds.
Memory lists the immutable kernel. Add the same size for private work, plus 16 bytes per input point.
Reuse here measures the emitted C helper. The public calls create a fresh plan per transform.

| Length | Kernel bytes | Setup | Reuse | Fresh | Direct | AVX2 fresh |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 17 | 1,024 | 1,247 | 2,659 | 4,046 | 3,633 | 3,343 |
| 97 | 4,096 | 5,900 | 12,896 | 19,652 | 126,677 | 14,715 |
| 257 | 16,384 | 23,764 | 50,424 | 75,500 | 993,683 | 58,549 |
| 1009 | 32,768 | 58,158 | 120,918 | 184,340 | 14,779,153 | 143,347 |
| 1440 | 65,536 | 140,775 | 282,554 | 457,801 | 29,262,040 | 315,260 |

All four tests passed on CLI `8e689fd4e7a751d26812e8212d96b24857e5bdb2f12411dc95d65858e65de6d6`.
Both C builds ran the numerical cases under ASan and UBSan.
The [complete reader comparison](energy.md#paired-fft-comparison) needs more samples before changing automatic dispatch.

## Signal contract before measurements

Use finite dimensionless binary64 lists. Limit a series or full convolution result to 1,048,576 positions.
Bound direct products and filter updates to 67,108,864 per call. Check every output for finiteness.
For input magnitudes up to 100 and lengths up to 4,096, allow absolute error 2e-8 and relative error 2e-10.
Check stable filter samples and delays within absolute and relative error 2e-12. Match peak indices and output lengths exactly.

* [Convolution](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.convolve.html) accepts two nonempty series.
  Full output has n+m−1 entries. Same takes n entries starting at floor((m−1)/2). Valid keeps only complete overlap.
  [Correlation](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.correlate.html) reverses the second input first.
  [FFT convolution](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.fftconvolve.html) pads both inputs to the next covering power of two.
  Direct mode needs only input copies and output. FFT mode adds two padded complex vectors.
* [Second-order sections](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.sosfilt.html) take six coefficients and two initial delays per row.
  Use one to 1,024 rows, with denominator leading coefficient one. Keep a private state copy and one output vector.
* [Peaks](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.find_peaks.html) exclude endpoints and round plateau midpoints down.
  Scan in order with at most half the input length in output indices.

## Results for 24.14 through 24.18 and 24.43

The [Rust kernels](../../../crates/prpl-stdlib/src/signal.rs) and [C kernels](../../../crates/prpl-backend-c11/c_src/std_signal.c) use the preceding contract.
Run [the five checks](../../../tests/hooks/test_signal.py) with SciPy 1.15.3 and NumPy 2.2.6. Pass the CLI as the first argument.
The [lesson](../../../tests/language/modules/signal.prpl) continues smoothing after a batch boundary.
All [65 outputs](../../../tests/language/signal.prpl) matched on the VM, C11, optimized C11, LLVM and Chromium.
Fifteen bad calls failed at line three before recovery. GCC ASan and UBSan passed.
The CLI had SHA-256 `9e8c0e5cbd18e8d8e54ba54067c9a3543e0f75f6bfc3066f41ac43ec464c18c3`.

The [local crossover probe](../../../tests/hooks/signal_time.c) compares two equal-length binary64 series in full mode.
Time each complete emitted operation including validation, workspace, output and arena rewind. Exclude input generation and process startup.
Alternate order for eleven batches. Each batch repeats 4,096 divided by the input length calls.
GCC used `-O3 -ffp-contract=off`. Each row shows the median nanoseconds per call. Maximum absolute error stayed below 7e-13.

| Length | Direct | FFT |
| ---: | ---: | ---: |
| 8 | 78 | 666 |
| 16 | 157 | 1,490 |
| 32 | 474 | 3,147 |
| 64 | 1,933 | 6,718 |
| 128 | 8,375 | 14,108 |
| 256 | 40,191 | 29,792 |
| 512 | 177,910 | 59,956 |
| 1024 | 734,582 | 122,573 |
| 2048 | 3,117,903 | 406,442 |
| 4096 | 12,785,787 | 1,178,857 |

FFT first won at length 256 among the sampled lengths. Keep the two algorithms explicit.
This development observation does not select a provider or establish a target-wide speed guarantee.
