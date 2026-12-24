# Interpolation for 24.26–27

## Contract before measurement

The first `std/interpolate` call returned null on the VM. Native emission referred to an undeclared variable.
Check missing standard module names at import time before execution or C emission.

Expose `linear(x,y,q)` and `pchip(x,y,q)` through the hosted standard module.
Use finite binary64 data and strictly increasing x. Both lists need the same length between 2 and 1,048,576.
A scalar query returns one number. A list returns one value per query in input order.
Bound the query count at 1,048,576. Allow an empty list. Reject out-of-range queries without extrapolating.
Use private copies of both series, the query list and one result list.
Cubic evaluation also uses one derivative per knot. Search the sorted knots by binary search.

* [Linear interpolation](https://numpy.org/doc/stable/reference/generated/numpy.interp.html) returns 4 between knots (0,2) and (2,6) at 1.
  Use weighted terms when subtracting the endpoints could overflow.
* [PCHIP](https://docs.scipy.org/doc/scipy/reference/generated/scipy.interpolate.PchipInterpolator.html) uses weighted harmonic slopes and limited one-sided endpoints.
  Reject nonfinite derivative arithmetic. Two samples give a line.
  Check irregular intervals, changes of direction, flat segments and both decreasing and increasing series.
  Stay within each segment's endpoint values. Recover all knot values exactly.

Compare with NumPy 2.2.6 and SciPy 1.15.3.
Allow absolute error at most 5e−13 times the larger of one and the maximum absolute sample.
Run the same cases in the VM, native C11, optimized C11, LLVM and the browser VM.
Check microcontroller and GPU rejection separately.

## Results

The [checker](../../../crates/prpl-check/src/soundness/stmt.rs) now checks an imported standard module against its registry.
Before the fix, checking an unknown module succeeded. The VM printed null and native C used an undeclared variable.
Run `python3 -B tests/hooks/test_module_aliases.py target/debug/prpl -v`.
All six tests passed. A misspelled standard module failed with E002 at the import, with and without an alias.
Correcting the path restored the same median on the VM and native runtime.

The [Rust implementation](../../../crates/prpl-stdlib/src/interpolate.rs) and [C implementation](../../../crates/prpl-backend-c11/c_src/std_interpolate.c)
share the [checker](../../../crates/prpl-check/src/soundness/interpolate.rs) contract through the operation catalog.
The [VM](../../../crates/prpl-vm/src/builtins_rt/interpolate.rs) validates its work allocation before copying data.
The runtime reuses one derivative vector for the full batch.

```sh
PRPL_NO_CACHE=1 UBSAN_OPTIONS=halt_on_error=1 uv run --no-project --with scipy==1.15.3 --with numpy==2.2.6 python -B tests/hooks/test_science.py target/debug/prpl Interpolation
PRPL_NO_CACHE=1 python3 -B tests/hooks/test_science_providers.py target/debug/prpl -v
PRPL_NO_CACHE=1 PRPL_BIN="$PWD/target/debug/prpl" cargo test --locked -p prpl-cli --test builtin_reference
```

| Input | SHA-256 |
| --- | --- |
| [Cases](../../../tests/language/interpolate.prpl) | `b54b5062bd9f0f8f1f25bc79921159f55c45ee11d6d8a1988e0f009de99dff77` |
| [Failures](../../../tests/language/interpolate.json) | `297a53d3c5a4d4b1e19551074dc379d453960da25abcfb4ed66f00e99ed336a1` |
| [Lesson](../../../tests/language/modules/interpolate.prpl) | `94fd2cdc58ae18166dfa21f8a41089c1363e0326356f3614706eeffd29a04bb8` |

All five [replay checks](../../../tests/hooks/test_science.py) and eight reference checks passed.
Each engine produced 24 lines and rejected 14 invalid expressions. Both methods recovered knots exactly.
The irregular grids covered 321 positions each. No segment overshot.
At minute one the lesson returned 4 for the line and 4.75 for the cubic. The flat interval stayed at 6.
Linear interpolation between opposite 1.7e308 endpoints returned zero at the midpoint.
The generated C passed ASan and UBSan. Both native binaries passed the dependency check.
The microcontroller build rejected the module with E015 and GPU calls failed with E022.
