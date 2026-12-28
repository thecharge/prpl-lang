# Shared PRPL Assets

This directory holds standalone `.prpl` programs reused across scripts, benchmarks, and tests. Source files load them instead of embedding inline code.

- `assets/prpl/perf/` — Candidate-bound performance protocol workloads (`scripts/verify_alpha87_perf.py`).
- `assets/prpl/scripts/` — Verification and mutation control programs (`scripts/verify_differential_and_scaling.py`, `scripts/c_runtime_mutations.py`).
- `assets/prpl/verify/` — Codec, union, memory-budget, and fault-preservation verification programs (`scripts/verify_alpha4.py`).
- `assets/prpl/web/` — Browser IDE, WASM VM/JIT, and LSP test programs (`web/test_ide_panes.mjs`, `web/test_builtin_runtime.mjs`, `web/test_web.mjs`).
