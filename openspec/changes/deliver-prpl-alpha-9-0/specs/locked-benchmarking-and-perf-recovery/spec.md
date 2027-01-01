## ADDED Requirements

### Requirement: Locked comparable measurement protocol before performance claims
Performance qualification SHALL lock the previous accepted release with traceable inputs, host configuration, compiler flags, corpus, sample counts, warm-up, CPU affinity, noise rules, and both PRPL variants (baseline and optimized) in `protocol.md` and `history.json`, recomputing medians directly from retained raw trials, RSS, section sizes, and dependencies. Mismatched hosts, compiler digests (`R11`), mixed historical/fresh gauntlet receipts (`R10`), or invalid router schemas (`R09`) SHALL fail closed.

#### Scenario: Mismatched compiler digest or mixed gauntlet receipt is rejected
- **WHEN** `scripts/lang_bench_results.py` or `benchmarks/run_gauntlet.sh` encounters a result whose compiler digest, source revision, or run ID differs from the active candidate
- **THEN** verification exits non-zero and refuses to certify or merge the stale measurement

### Requirement: Recovery of baseline, optimized, helper, matched-kernel, FFI, and binary-size regressions
Every comparable median across both PRPL baseline and optimized variants SHALL NOT regress against the locked prior release; optimized PRPL SHALL rank `1–3` separately on `W1`, `W2`, `W3`, `W5`, and `W6` of the configured `lang-bench-360` suite (with `W4` reported separately within matching sharing models only and zero cross-language rank); native helper loops (`X28`: `log`, `exp`, `clz`, `max`, `matmul`) SHALL meet the `<= 3x` ceiling on an idle pinned host; full matched-kernel benchmarks (`X29`) SHALL pass all required backends with dispersion; FFI benchmarks (`X31`) SHALL measure native bulk WASM ABI alongside C, C++, and Python/NumPy and exit non-zero when a required host is unavailable; and binary size + gateway policy budgets (`PERF-005`, `PERF-011`, `PERF-012`) SHALL pass (`raw-trials`, `ranks.csv`, `size.diff`).

#### Scenario: Full 360 suite and helper/FFI harnesses pass locked regression and rank criteria
- **WHEN** the sealed release binary runs the complete `lang-bench-360`, gateway, helper, matched-kernel, and FFI suites on a quiet pinned host
- **THEN** baseline and optimized medians show zero regression, optimized W1–W3/W5/W6 each rank `<= 3`, W4 is isolated, and all size and policy budgets pass
