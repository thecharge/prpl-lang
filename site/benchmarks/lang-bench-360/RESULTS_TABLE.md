# Master Performance & Capability Table — `lang-bench-360`

All measurements come verbatim from [`results.json`](results.json).
Runs used AMD Ryzen 7 PRO 8840HS, Ubuntu 24.04 Docker, `taskset -c 0-7`, and `hyperfine 2.0.0`.
All 84 executable binaries passed 10+ runs after warmup and 100% golden-hash checks.

## 1. Unified 9-Language Master Comparison (W1–W6)

| Language | W1 Ingest (605 MiB) Base → Opt | W2 Signal (2M ev) Base → Opt | W3 Ledger (1M tx) Base → Opt | W4 Concurrent (4M ops) Base → Opt | W5 Edge Cold / Stripped / RSS | W6 Radix (1M px) Base → Opt | Compile (W3 Opt) Cold / Incr | Assurance Level | Primary Superpower |
|---|---|---|---|---|---|---|---|---|---|
| **C** (GCC 13.3) | 615.5 → 27.9 ms | 18.0 → 16.7 ms | 11.0 → 9.6 ms | 51.4 → 6.1 ms | 1.20 ms / 14 KiB / 1.27 MiB | 11.2 → 9.4 ms | **105 ms** / 103 ms | L1–L2 (ASan/UBSan) | Raw `mmap`+AVX2 ceiling & tiny builds |
| **Rust** (1.101.0) | 961.0 → 392.3 ms | 18.7 → 17.0 ms | 10.8 → **8.4 ms** | 40.0 → 6.5 ms | 1.28 ms / 278 KiB / 1.82 MiB | 10.3 → **9.2 ms** | 1,650 ms / 1,625 ms | L1–L3 (Borrow checker, Miri, Kani) | #1 W3 Ledger & W6 Radix + mature ecosystem |
| **Zig** (0.17.1) | 1,964.9 → 311.8 ms | 18.4 → 16.6 ms | 11.7 → 9.6 ms | 51.2 → 5.4 ms | 1.25 ms / **6 KiB** / 1.71 MiB | 10.8 → 9.4 ms | 9,850 ms / 9,612 ms | L1–L2 (ReleaseSafe, comptime) | **6 KiB** edge binary & native `@Vector` SIMD |
| **C3** (0.8.7) | 561.2 → 303.7 ms | 17.5 → **15.4 ms** | 11.3 → 10.2 ms | 54.2 → 4.8 ms | 1.04 ms / 15 KiB / 1.39 MiB | 10.3 → 9.9 ms | 1,410 ms / 1,230 ms | L1–L3 (`@require`/`@ensure` DbC) | **#1 W2 Signal (15.4 ms)** & C-ABI contracts |
| **Odin** (dev-2026-12) | 1,270.2 → 342.0 ms | 18.4 → 16.3 ms | 12.0 → 10.1 ms | 28.7 → 4.9 ms | 1.29 ms / 210 KiB / 1.88 MiB | 12.0 → 10.1 ms | 2,449 ms / 2,453 ms | L1–L2 (Bounds checks, `#soa`) | Strong W2 & W4 speed + clean data ergonomics |
| **PRPL** (1.0.0-alpha.8.6) | 3,393.8 → **27.7 ms** (**1.75 MiB**) | 31.0 → 16.3 ms (**0.25 MiB**) | 9.6 → **8.9 ms** (**Z3 PROVED**) | 4.8 → **3.8 ms** (**1,047 Mops/s**) | **0.76 ms** / 85 KiB / **0.30 MiB** | 15.4 → **9.9 ms** (`sort.radix_parallel`) | 2,559 ms / **15 ms** | **L1–L4** (Vendored Z3 `prove`, `mem.limit`, E017) | **#1 W1 (27.7 ms / 1.75 MiB), #1 W4 (3.82 ms), #1 W5 (0.76 ms), #1 RSS, #2 W3 + Z3** |
| **Blood** (0.0.22) | 582.3 → 380.3 ms | 18.5 → 19.1 ms | 10.4 → 10.7 ms | 12.4 → 12.4 ms | 1.31 ms / 85 KiB / 1.66 MiB | 17.3 → 16.3 ms (64-bit `u64`) | 1,198 ms / **6 ms** | **L1–L3** (Typed effects, linear types, `--fuzz`) | **6 ms incremental rebuilds** + typed effects + `blood guide` |
| **Koru** (0.1.7) | *Blocked* (Zig 0.17 incompat) | *Blocked* | *Blocked* | *Blocked* | *Blocked* | *Blocked* | *Blocked* | L3 (Phantom obligations, continuations) | Explicit continuations (blocked on Zig 0.17) |
| **Rattle** (research) | *Blocked* (4–6h bootstrap) | *Blocked* | *Blocked* | *Blocked* | *Blocked* | *Blocked* | *Blocked* | **L4** (AnTT → x86-64 proof) | Machine-checked verification to x86-64 bytes |

## 2. Detailed Statistical Breakdown (Median, p95, Peak RSS)

### Workload 1 — 605.21 MiB NDJSON Ingestion (`4,200,000` lines, 10 runs)

| Language | Base / Opt Median (ms) | Opt p95 (ms) | Opt Throughput (MiB/s) | Base / Opt Peak RSS (MiB) |
|---|---:|---:|---:|---:|
| **PRPL** | 3,393.82 / **27.67** | 30.56 | **21,871.6** | **0.30 / 1.75** |
| **C** | 615.51 / 27.91 | **29.44** | 21,688.2 | 1.64 / 606.45 |
| **C3** | 561.22 / 303.71 | 317.42 | 1,992.7 | 1.57 / 606.64 |
| **Zig** | 1,964.91 / 311.83 | 321.94 | 1,940.8 | 1.90 / 608.99 |
| **Odin** | 1,270.21 / 342.03 | 357.63 | 1,769.5 | 606.75 / 606.96 |
| **Blood** | 582.32 / 380.25 | 397.10 | 1,591.6 | 606.74 / 607.18 |
| **Rust** | 961.00 / 392.35 | 405.62 | 1,542.5 | 1.79 / 607.02 |

### Workload 5 — Cold-Start & Edge Footprint (30 runs, `--shell=none`)

| Language | Base / Opt Cold (ms) | Opt p95 (ms) | Stripped Size (Opt) | `zstd -19` Size (Opt) | Peak RSS (Opt) |
|---|---:|---:|---:|---:|---:|
| **PRPL** | **0.81 / 0.76** | **1.10** | 85 KiB | 41.6 KiB | **0.30 MiB** |
| **C3** | 1.00 / 1.04 | 1.46 | 15 KiB | 4.3 KiB | 1.39 MiB |
| **C** | 1.08 / 1.20 | 1.54 | 14 KiB | **2.0 KiB** | 1.27 MiB |
| **Zig** | 1.21 / 1.25 | 1.54 | **6 KiB** | **2.0 KiB** | 1.71 MiB |
| **Rust** | 1.50 / 1.28 | 1.71 | 278 KiB | 127.9 KiB | 1.82 MiB |
| **Odin** | 1.11 / 1.29 | 1.61 | 210 KiB | 87.6 KiB | 1.88 MiB |
| **Blood** | 1.17 / 1.31 | 1.64 | 85 KiB | 43.4 KiB | 1.66 MiB |

### Workload 6 — 1000×1000 px Image Radix Sort (`1,000,000` 32-bit pixels, 10 runs)

| Language | Base / Opt Median (ms) | Opt p95 (ms) | Opt Throughput (Mpx/s) | Peak RSS (Opt) | Notes |
|---|---:|---:|---:|---:|---|
| **Rust** | 10.26 / **9.22** | 10.39 | **108.5** | 9.37 MiB | 32-bit `u32` (8 MiB working set) |
| **C** | 11.15 / 9.36 | **10.16** | 106.9 | 9.07 MiB | 32-bit `u32` (8 MiB working set) |
| **Zig** | 10.80 / 9.44 | 11.51 | 105.9 | 9.34 MiB | 32-bit `u32` (8 MiB working set) |
| **C3** | 10.34 / 9.94 | 11.56 | 100.7 | **9.02 MiB** | 32-bit `u32` (8 MiB working set) |
| **PRPL** | 15.42 / **9.94** | 10.94 | 100.6 | 15.00 MiB | 64-bit `int` + native `sort.radix_parallel` |
| **Odin** | 12.01 / 10.14 | 11.57 | 98.6 | 9.31 MiB | 32-bit `u32` (8 MiB working set) |
| **Blood** | 17.28 / 16.25 | 17.21 | 61.5 | 16.91 MiB | 64-bit `u64` (16 MiB working set) |

## 3. Visualizations

Open [`VISUALIZATIONS/report.html`](VISUALIZATIONS/report.html) for the interactive report.
You can also inspect each SVG chart directly:
* [`VISUALIZATIONS/perf_comparison.svg`](VISUALIZATIONS/perf_comparison.svg) — Baseline vs. Optimized normalized bars
* [`VISUALIZATIONS/memory_rss.svg`](VISUALIZATIONS/memory_rss.svg) — Peak RSS memory footprint comparison
* [`VISUALIZATIONS/radar_360.svg`](VISUALIZATIONS/radar_360.svg) — 360-degree radar across 6 pillars
* [`VISUALIZATIONS/pareto_frontier.svg`](VISUALIZATIONS/pareto_frontier.svg) — LLM cost vs. performance and assurance
* [`VISUALIZATIONS/wins_matrix.svg`](VISUALIZATIONS/wins_matrix.svg) — Winner heatmap by workload
