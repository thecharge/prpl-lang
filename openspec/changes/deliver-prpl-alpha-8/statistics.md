# Statistical inference for 24.35–40

## Contract before measurement

Use binary64. Keep the existing empty median result, null.
The native median of two 1.7e308 samples overflowed before this change. The VM returned the input exactly.
The other five operations were absent. Checking `stats.normal_cdf(0.0)` produced E002.
Extend the same module. Keep its original reductions available on existing targets.
Use the hosted VM, C11, LLVM and browser VM for the new methods. Reject GPU and microcontroller calls.

* `median(samples)` sorts a private copy. Check singleton, odd, even, extreme, opposite and subnormal midpoints exactly.
* [pearsonr(x,y)](https://docs.scipy.org/doc/scipy/reference/generated/scipy.stats.pearsonr.html) returns statistic, pvalue and iterations.
  Inputs need equal lengths and nonconstant values. With two points return an exact signed unit coefficient and probability one.
* [ttest_ind(x,y)](https://docs.scipy.org/doc/scipy/reference/generated/scipy.stats.ttest_ind.html) uses Welch's unequal variance test.
  Return statistic, df, pvalue and iterations. Reject zero combined variance.
* [normal_cdf(x)](https://docs.scipy.org/doc/scipy/reference/generated/scipy.special.ndtr.html) returns a standard normal probability for a finite scalar.
  Use the complementary error function. Check the negative tail through −37 with relative error at most 5e−13.
* [zscore(samples)](https://docs.scipy.org/doc/scipy/reference/generated/scipy.stats.zscore.html) uses population variance. Reject constant input.
* [linregress(x,y)](https://docs.scipy.org/doc/scipy/reference/generated/scipy.stats.linregress.html) returns slope, intercept, rvalue, pvalue, stderr, intercept_stderr and iterations.
  Reject constant predictors. Constant responses give slope zero and probability one.

For the new list methods accept 2 to 1,048,576 finite floats per list.
Keep a private working copy per list and constant workspace for the [incomplete beta fraction](https://dlmf.nist.gov/8.17).
Cap the fraction at 256 steps. Report failure on exhaustion.
Use two-sided probabilities. Compare coefficients, scores, uncertainty and degrees of freedom within 5e−12 absolute or relative error.
Allow 5e−11 relative or 1e−14 absolute error for two-sided probabilities. Check extreme scales separately.
Use SciPy 1.15.3 and NumPy 2.2.6 as independent test references.

## Results

The [statistical code](../../../crates/prpl-stdlib/src/inference.rs), [VM](../../../crates/prpl-vm/src/builtins_rt/inference.rs)
and [native kernel](../../../crates/prpl-backend-c11/c_src/std_inference.c) use a common power of two per sample.
Center around the first observation. Compensate both the sum and the cross product.
The native [median](../../../crates/prpl-backend-c11/c_src/std_data.c) halves large values before addition.
The [checker](../../../crates/prpl-check/src/soundness/inference.rs) distinguishes list, scalar and named record results.

```sh
PRPL_NO_CACHE=1 UBSAN_OPTIONS=halt_on_error=1 uv run --no-project --with scipy==1.15.3 --with numpy==2.2.6 python -B tests/hooks/test_inference.py target/debug/prpl -v
PRPL_NO_CACHE=1 python3 -B tests/hooks/test_science_providers.py target/debug/prpl -v
cargo test --locked -p prpl-stdlib --lib
PRPL_NO_CACHE=1 PRPL_BIN="$PWD/target/debug/prpl" cargo test --locked -p prpl-cli --test builtin_reference
```

| Input | SHA-256 |
| --- | --- |
| [Cases](../../../tests/language/inference.prpl) | `319dc18cf36bbfcec4f280cfb0959d78bcac56d8c5a9e699c46d18c61b5c398e` |
| [Failures](../../../tests/language/inference.json) | `8267ad5165ed00d31e010eda7b721dbee78d287fec4cd703ebb26f2c877bc141` |
| [Lesson](../../../tests/language/modules/stats.prpl) | `966fd02e194ba689af0d476eaf366b6893161a37d2c854e35fa50315eac57c98` |

All five [tests](../../../tests/hooks/test_inference.py) passed with 55 lines and 16 rejected inputs per engine.
The VM, both C11 modes, LLVM and [Chromium](../../../web/test_inference.mjs) met the bounds above.
GCC ran the numeric cases under ASan and UBSan.
Both native links passed the dependency check. The test only allows system libc and libm for Linux LLVM.
All eight reference checks passed with a fixed CLI copy after an earlier run detected a changed compiler.
The ESP32-C61 object build rejected the five new operations and accepted the median program.
The GPU checker rejected normal_cdf and accepted ordinary arithmetic. No device ran these programs.

The initial perfect line gave probability zero against 9.003163161571059e−11 in SciPy 1.15.3.
The [reference implementation](https://github.com/scipy/scipy/blob/v1.15.3/scipy/stats/_stats_py.py#L9795) adds 1e−20 to each denominator factor.
We applied this only to the fitted slope test. The original tolerance passed without adjustment.
The continued fraction stopped with a convergence error at a forced one-step budget and succeeded at 256 steps.

The even median was 2.5. Both runtimes returned 1.7e308 for two identical extreme entries.
The decreasing example returned correlation −1. Equal means returned Welch statistic zero and probability one.
The standard normal probability at zero was 0.5. Population standardization of [1,3] gave [−1,1].
The fitted slope and intercept were 2 and 1. Changing the scale by 1e300 or 1e−300 preserved the tested scores.
