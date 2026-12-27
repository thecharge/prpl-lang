# Alpha.8.6 performance work for beta

The owner moved nonessential performance work to beta after W5 placed first.
[Beta tasks 6.3 and 8.3](../tasks.md) remain open.
This record leaves every measurement, ranking rule, release check and historical failure intact.

## Evidence

Use `git show 98dd4965:lang-bench-360/results.json` for the [recorded run](../../deliver-prpl-alpha-8/alpha86-recovery.md#clean-compiler-pair-e035698b).
The compiler SHA-256 was `e035698b447d0fb8b7193f1ec908e1e3ddb108222c5600a649b9e0ba94cb6ec3`.
The report SHA-256 was `d890e6e68933a2aa6927c8f66a1efa37d6c041ec3c516d2cdff088bdd646b3aa`.
The independent Docker comparison measured 12 PRPL variants and verified 72 unchanged peer results.
The 84 variants contain 1,120 samples. PRPL placed first on all five comparable optimized workloads.
W4 uses different sharing models. Keep it unranked. W1 and W4 each started eight workers in both modes.

The table preserves medians in milliseconds. Each compiler column names the start of its SHA-256 digest.
The earlier local report for `5d742adb` starts with `c3aca8f4`. Its W1 optimized source differed.
The remaining columns use reports from `74d0a749`, `718566cc` and `98dd4965`, in that order.
All twelve PRPL executable hashes matched across those three runs. Timing still varied.

| Open item | Reference commit | Target ms | 5d742adb | 0a750a20 | 9416e7db | e035698b |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| W1 optimized | 1618c1e0 | 31.707 | 34.686 | 30.152 | 30.638 | 31.997 |
| W3 baseline | 72a8f075 | 9.438 | 9.049 | 9.291 | 9.237 | 9.497 |
| W5 baseline | 1618c1e0 | 0.185 | 0.177 | 0.238 | 0.167 | 0.213 |
| W5 optimized | 72a8f075 | 0.122 | 0.162 | 0.191 | 0.168 | 0.172 |

W5 optimized also missed 0.150 ms at `1618c1e0`. Earlier LLVM builds omitted package sandbox setup.
Keep the historical targets visible and retain the corrected policy in both modes.
Alpha.8.5 timed W5 differently and lacked W6. Keep those comparisons separate.

## Runtime medians

Each item remains open. Use the existing ten matched pairs under task 8.3 to distinguish repeatable effects from host variation.
Keep every sample. Reproduce the official matrix independently on the same candidate and report each missed target.

- **W1 ingestion.** Review repeated byte loads at `crates/prpl-backend-c11/src/emit_val/unboxed/algo.rs#L102`.
  Reuse adjacent reads only when bounds and input identity hold.
  **Verify** the 31.707 ms target, all three reference vectors and variable timestamp widths.
  Force a short row and a changed offset through the checked path. Restore valid input and compare checksums.
- **W3 ledger.** Reuse proven list bounds across stable accesses in `crates/prpl-backend-c11/src/emit_val/unboxed/lists.rs#L707`.
  **Verify** the 9.438 ms target, supply, accepted and rejected counts, chain and existing proof.
  Invalidate a bound by mutation. Confirm the original fault location and replay a valid transaction.
- **W5 startup.** Profile first-page allocation in `crates/prpl-backend-c11/c_src/rt_core.c#L447`.
  The initial-page experiment saved 8.641 and 4.283 microseconds but added 144 bytes.
  Reduce startup mappings while preserving ownership, memory limits, tracing, Landlock and seccomp.
  **Verify** both W5 median targets with dynamic payloads and exact FNV output.
  Deny a forbidden operation, restore the allowed input and recheck all three executable sizes.

## Baseline builds

`lang-bench-360/harness/bench_runner.py#L245` records two invocations. Each number below is one observation in milliseconds.
Omitting 110,853 bytes of generated frame source did not establish a build improvement.

| Invocation | 1618c1e0 | 74d0a749 | 718566cc | 98dd4965 |
| --- | ---: | ---: | ---: | ---: |
| W1 first | 8282.0 | 10095.0 | 10282.2 | 10703.3 |
| W4 first | 1572.1 | 1663.9 | 1666.6 | 1699.5 |
| W6 first | 1305.7 | 1509.7 | 1304.1 | 1337.6 |
| W3 repeat | 15.7 | 17.4 | 16.3 | 16.8 |

- **First builds.** Separate object and link timings in SQLite at `crates/prpl-backend-c11/src/units.rs#L176`, including single-unit builds.
  **Verify** W1, W4 and W6 against the first column with the standard Docker build order.
  Compare cold and populated toolchain caches separately in diagnostics. Invalidate one input and verify restoration with identical executable bytes.
- **W3 repeat.** Remove redundant cache-hit work in `crates/prpl-backend-c11/src/cas_cache.rs#L210` while retaining integrity checks.
  **Verify** the 15.7 ms reference, reject a corrupt entry, then rebuild and confirm a valid hit.
  Check the same program with caching disabled.

## Tail latency and memory

These are observations from `98dd4965` against `1618c1e0` and `72a8f075`. Each triple follows that order.
Compare PRPL with itself for W4. These p95 values measure whole-process duration, separate from W4 operation latency.

| Metric | Baseline | Optimized |
| --- | --- | --- |
| W1 p95 ms | — | 44.628 / 44.559 / 35.038 |
| W3 p95 ms | 11.722 / 10.649 / 10.943 | — |
| W4 p95 ms | 7.487 / 5.353 / 4.254 | 4.361 / 4.477 / 4.161 |
| W5 p95 ms | 0.426 / 0.325 / 0.353 | 0.316 / 0.289 / 0.274 |
| W1 peak RSS KiB | — | 1160 / 1152 / 1152 |
| W2 peak RSS KiB | — | 316 / 256 / 324 |
| W3 peak RSS KiB | — | 316 / 260 / 256 |
| W4 peak RSS KiB | — | 1284 / 1280 / 1280 |
| W6 peak RSS KiB | 15788 / 15744 / 15744 | 15432 / 15360 / 15232 |

A dash omits a result that exceeded neither reference. Check all twelve rows during replay.

- **Tails.** Recompute nearest-rank p95 from every series using `lang-bench-360/harness/bench_runner.py#L336`.
  Ten samples make p95 the maximum. W5 uses 30 samples.
  **Verify** each increase with paired runs. Reject a missing sample and recover from the intact report.
- **RSS.** Compare the separate process reading at `lang-bench-360/harness/bench_runner.py#L318` with observed allocation profiles from task 2.2.
  **Verify** the correct child and units using touched pages. Reject missing counter output and restore the measurement.
  Report repeatable increases separately from sampling variation.

## Browser module

The file `web/pkg/prpl_wasm_web_bg.wasm` grew from 4,827,655 bytes at alpha.8.5 to 4,946,223 at both reference commits.
It reached 4,996,952 bytes at `74d0a749`, 5,049,564 at `718566cc` and 5,049,551 at `98dd4965`.
The last module exceeded the two alpha.8.6 references by 103,328 bytes.

- **Browser size.** Attribute growth by WebAssembly section and remove duplicate code under `crates/prpl-wasm-web/src/lib.rs#L32`.
  Pin the build tools from `scripts/build_web_wasm.sh#L8`. Record raw and transferred sizes separately.
  **Verify** the reduction against both local and older references. Compare the IDE and portal module hashes.
  Reject a stale module, restore the verified build and replay browser VM, JIT, diagnostics, hypergraph and cancellation checks.
