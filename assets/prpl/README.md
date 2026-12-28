# Shared PRPL Assets

This directory holds standalone `.prpl` programs reused across scripts, benchmarks, and tests. Source files load them instead of embedding inline code.

- `assets/prpl/perf/` — Candidate-bound performance protocol workloads (`scripts/verify_alpha87_perf.py`).
- `assets/prpl/verify/` — Codec, union, memory-budget, and fault-preservation verification programs (`scripts/verify_alpha4.py`).
