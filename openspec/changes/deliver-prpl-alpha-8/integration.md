# Adaptive integration for 24.24–25

## Contract before measurement

The first import of `std/integrate` failed with E002.
Use finite binary64 arguments and PRPL callbacks. Reject a nonfinite callback value, intermediate overflow or failure to converge with F002.
Check tolerance in [1e−14,1) and integer limits in [1,4096] with F009.
Verify reversed limits, zero length and a repair after rejection.
Replay the VM, C11, optimized C11, LLVM and Chromium with SciPy 1.15.3 and NumPy 2.2.6.
Run generated C with ASan and UBSan. Reject MCU and GPU calls.

* [quad](https://docs.scipy.org/doc/scipy/reference/generated/scipy.integrate.quad.html) takes f(x), a, b, tolerance and the interval limit.
  Use the [embedded Gauss–Kronrod rule](https://netlib.org/quadpack/dqk15.f) with 7 and 15 points.
  Store endpoints, estimate and error per interval. Split the largest estimated error first.
  Use the absolute rule difference with a roundoff floor. Sum estimates and errors over current intervals.
  Stop at tolerance times the larger of one and the absolute integral. Return value, error, intervals and evaluations.
  Check x², an exponential and a corner against analytic integrals within 1e−10. Check callback counts and estimated errors.
  Error estimates cannot guarantee accuracy if sampling misses a narrow feature.
* [solve_ivp](https://docs.scipy.org/doc/scipy/reference/generated/scipy.integrate.RK45.html) takes f(t,y), start, end, initial scalar value, tolerance and a step budget.
  Use the [Dormand–Prince coefficients](https://github.com/scipy/scipy/blob/v1.15.3/scipy/integrate/_ivp/rk.py#L357-L368) for the embedded fourth and fifth order pair.
  Start by trying the full interval. Halve rejected steps. Double accepted steps when error is below 1/32 of the target.
  Scale tolerance by the larger of one and the absolute state at either endpoint.
  Store accepted times and values, including the initial point. Return times, values, steps, attempts and evaluations.
  Count seven evaluations per trial. Reject exhaustion and steps too small to advance time.
  Compare every sample against exponential decay and a time-dependent derivative within 1e−8 at tolerance 1e−11.
  Exercise backward integration. Keep stiff systems and vector states outside this scalar method.

## Results

Run `uv run --no-project --with scipy==1.15.3 --with numpy==2.2.6 python -B tests/hooks/test_science.py target/debug/prpl -v Integration`.
All five [replay checks](../../../tests/hooks/test_science.py) passed. The [program](../../../tests/language/integrate.prpl) exercised named functions and capturing lambdas.
All five engines returned 45 lines and rejected 18 [invalid calls](../../../tests/language/integrate.json) before recovery.
Generated C passed ASan and UBSan. Both native targets passed the dependency check.
MCU and GPU probes returned E015 and E022.

* The integral of x² from 0 to 1 was 0.3333333333333333 with 15 evaluations.
  Reversing the bounds negated the result. Equal bounds used zero evaluations.
* The integral of |x−0.3| was 0.2899999999987332 across 16 intervals and 465 evaluations.
  The estimated error of 4.56e−12 covered the difference from 0.29.
* The first decay trajectory took 61 accepted steps in 67 attempts and 469 evaluations on the VM.
  Every accepted state agreed with the analytic result and SciPy within 1e−8.
  Backward integration also passed. A single trial correctly failed on the tight tolerance case.

| Input | SHA-256 |
| --- | --- |
| Cases | `0995e5dd50d62a84c93d727513fe455c4f749ee7605f6995efa4e8d1ebc73a9b` |
| Rejections | `ccfed3a7903db25dc2606c575d6cf28bb832b3501f4ae304744281079812d944` |
| Lesson | `24d0057c6796778af3a19ad8d01d97d01182881fe8e802c092a5b4a60983a7eb` |
