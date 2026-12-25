# Master Performance & Capability Table — `lang-bench-360`

All measurements come verbatim from [`results.json`](results.json).
Runs used AMD Ryzen 7 PRO 8840HS, Ubuntu 24.04 Docker, `taskset -c 0-7`, and `hyperfine 2.0.0`.
Every executable binary passed 10+ runs after warmup and 100% golden-hash checks.

## 1. Unified 9-Language Master Comparison

| Language | W1 Ingest (605 MiB) Base → Opt | W2 Signal (2M ev) Base → Opt | W3 Ledger (1M tx) Base → Opt | W4 Concurrent (4M ops) Base → Opt | W5 Edge Cold-Start / Stripped / RSS | Compile (W3 Opt) Cold / Incr | Assurance Level | LLM Iters / Est. Tokens | Primary Superpower |
|---|---|---|---|---|---|---|---|---|---|
| **C** (GCC 13.3) | 610.9 → **18.8 ms** (32,197 MiB/s) | 18.8 → 16.5 ms (121.4 Mev/s) | 11.1 → 9.9 ms (100.7 Mtx/s) | 51.6 → 6.2 ms (642.3 Mops/s) | 1.09 ms / 14 KiB / 1.24 MiB | **96 ms** / 94 ms | L1–L2 (ASan/UBSan) | **1** / ~6.0k | Raw `mmap`+AVX2 zero-copy ceiling & tiny builds |
| **Rust** (1.101.0) | 932.6 → 377.4 ms (1,604 MiB/s) | 18.3 → 17.2 ms (116.2 Mev/s) | 11.6 → **8.4 ms** (119.3 Mtx/s) | 39.7 → 6.0 ms (663.2 Mops/s) | 1.28 ms / 278 KiB / 1.95 MiB | 1,647 ms / 1,684 ms | L1–L3 (Borrow checker, Miri, Kani) | **1** / ~7.0k | Zero-unsafe peak performance + mature prod ecosystem |
| **Zig** (0.17.1) | 1,936.1 → 315.7 ms (1,917 MiB/s) | 17.7 → 16.3 ms (122.9 Mev/s) | 10.9 → 9.5 ms (105.3 Mtx/s) | 51.2 → 5.5 ms (729.0 Mops/s) | 1.19 ms / **5 KiB** / 1.77 MiB | 9,519 ms / 9,444 ms | L1–L2 (ReleaseSafe checks, comptime) | 3 / ~9.2k | **5 KiB** edge binaries + native `@Vector` SIMD |
| **C3** (0.8.7) | 555.0 → 317.2 ms (1,908 MiB/s) | 16.9 → **15.6 ms** (128.3 Mev/s) | 10.6 → 10.5 ms (95.2 Mtx/s) | 53.8 → **4.7 ms** (845.7 Mops/s) | 1.11 ms / 14 KiB / 1.51 MiB | 1,160 ms / 1,137 ms | L1–L3 (`@require`/`@ensure` DbC, stack cap) | 3 / ~7.9k | Fastest W2 & W4 + C-ABI DbC contracts & stack safety |
| **Odin** (dev-2026-12) | 1,276.1 → 347.4 ms (1,742 MiB/s) | 18.0 → 16.6 ms (120.5 Mev/s) | 11.4 → 10.1 ms (99.4 Mtx/s) | 29.2 → 4.8 ms (840.9 Mops/s) | 1.22 ms / 210 KiB / 1.85 MiB | 2,427 ms / 2,416 ms | L1–L2 (Bounds checks, `#soa`) | 2 / ~6.9k | Data-oriented ergonomics + near-C throughput |
| **PRPL** (1.0.0-alpha.8.1) | 3,191.3 → **67.1 ms** (**2.02 MiB RSS**) | 33.0 → **20.4 ms** (**0.26 MiB RSS**) | 10.9 → **9.6 ms** (**Z3 PROVED**) | 4.9 → **2.7 ms** (**1,459 Mops/s**) | **0.83 ms** / 79 KiB / **0.26 MiB** | 2,590 ms / **16 ms** | **L1–L4** (Vendored Z3 SMT `prove`, `mem.limit`, capabilities, E017) | 4 / ~10.1k | **#1 W4 (2.7 ms), #1 cold start (0.83 ms), #1 RSS, #2 W1 (67 ms / 9.0 GiB/s), Z3 proofs** |
| **Blood** (0.0.22) | 588.0 → 381.9 ms (1,585 MiB/s) | 18.3 → 19.2 ms (109.3 Mev/s) | 9.9 → 9.7 ms (103.5 Mtx/s) | 11.8 → 11.7 ms (340.6 Mops/s) | 1.14 ms / 85 KiB / 1.72 MiB | 1,196 ms / **6 ms** | **L1–L3** (Typed effects, linear types, `@budget`, `--fuzz`/`--asan`) | 2 / ~9.0k | **6 ms incremental rebuilds**, C-class speed + typed effects + best agent CLI (`blood guide`) |
| **Koru** (0.1.7) | *Blocked* (Zig 0.17 incompat) | *Blocked* | *Blocked* | *Blocked* | *Blocked* | *Blocked* | L3 (Phantom obligations, continuations) | 2 / ~3.3k | Explicit event continuations & `std/signal` (blocked on Zig 0.17) |
| **Rattle** (research) | *Blocked* (4–6h bootstrap) | *Blocked* | *Blocked* | *Blocked* | *Blocked* | *Blocked* | **L4** (End-to-end AnTT → x86-64 proof) | 1 / ~3.4k | Machine-checked verification down to x86-64 bytes |

## 2. Detailed Statistical Breakdown (Median, p95, Stddev, Peak RSS)

### Workload 1 — 605.21 MiB NDJSON Ingestion (`4,200,000` lines, 10 runs)

| Language | Phase | Median (ms) | p95 (ms) | Stddev (ms) | Throughput (MiB/s) | Peak RSS (MiB) |
|---|---|---:|---:|---:|---:|---:|
| **C** | Baseline / Optimized | 610.87 / **18.80** | 631.55 / 20.93 | 12.1 / 1.3 | 990.7 / **32,197.1** | 1.72 / 606.63 |
| **Zig** | Baseline / Optimized | 1,936.10 / 315.72 | 1,949.14 / 329.82 | 12.4 / 9.8 | 312.6 / 1,916.9 | 1.88 / 609.10 |
| **C3** | Baseline / Optimized | 555.00 / 317.17 | 614.70 / 344.11 | 28.4 / 15.1 | 1,090.5 / 1,908.2 | 1.64 / 606.96 |
| **Odin** | Baseline / Optimized | 1,276.08 / 347.35 | 1,285.68 / 366.48 | 7.1 / 11.4 | 474.3 / 1,742.3 | 606.94 / 607.32 |
| **Rust** | Baseline / Optimized | 932.60 / 377.36 | 941.16 / 391.75 | 8.2 / 9.1 | 648.9 / 1,603.8 | 2.14 / 607.17 |
| **Blood** | Baseline / Optimized | 587.98 / 381.91 | 600.51 / 400.68 | 7.5 / 12.3 | 1,029.3 / 1,584.7 | 606.64 / 607.30 |
| **PRPL** | Baseline / Optimized | 3,191.27 / **67.13** | 3,555.93 / 78.08 | 124.2 / 4.8 | 189.6 / **9,015.1** | **0.26 / 2.02** |

### Workload 5 — Cold-Start & Edge Footprint (30 runs, `--shell=none`)

| Language | Base Cold (ms) | Opt Cold (ms) | Opt p95 (ms) | Stripped Size (Opt) | `zstd -19` Size (Opt) | Peak RSS (Opt) |
|---|---:|---:|---:|---:|---:|---:|
| **PRPL** | **0.92** | **0.83** | **1.05** | 79 KiB | 39.9 KiB | **0.26 MiB** |
| **C** | 1.09 | 1.09 | 1.43 | 14 KiB | 4.6 KiB | 1.24 MiB |
| **C3** | 1.07 | 1.11 | 1.50 | 14 KiB | 4.8 KiB | 1.51 MiB |
| **Blood** | 1.12 | 1.14 | 1.63 | 85 KiB | 34 KiB | 1.72 MiB |
| **Zig** | 1.22 | 1.19 | 1.81 | **5 KiB** | **2.2 KiB** | 1.77 MiB |
| **Odin** | 1.12 | 1.22 | 1.62 | 210 KiB | 82 KiB | 1.85 MiB |
| **Rust** | 1.29 | 1.28 | 1.72 | 278 KiB | 112 KiB | 1.95 MiB |

## 3. Visualizations

Open [`VISUALIZATIONS/report.html`](VISUALIZATIONS/report.html) for the interactive report.
You can also inspect each SVG chart directly:
* [`VISUALIZATIONS/perf_comparison.svg`](VISUALIZATIONS/perf_comparison.svg) — Baseline vs. Optimized normalized bars
* [`VISUALIZATIONS/radar_360.svg`](VISUALIZATIONS/radar_360.svg) — 360-degree radar across 6 pillars
* [`VISUALIZATIONS/pareto_frontier.svg`](VISUALIZATIONS/pareto_frontier.svg) — LLM cost vs. performance and assurance
* [`VISUALIZATIONS/wins_matrix.svg`](VISUALIZATIONS/wins_matrix.svg) — Winner heatmap by workload
