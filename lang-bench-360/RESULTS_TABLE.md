# Master Performance & Capability Table — `lang-bench-360`

All measurements come verbatim from [`results.json`](results.json).
Runs used AMD Ryzen 7 PRO 8840HS, Ubuntu 24.04 Docker, `taskset -c 0-7`, and `hyperfine 2.0.0`.
All 84 executable binaries passed 10+ runs after warmup and 100% golden-hash checks.

## 1. Unified 9-Language Master Comparison (W1–W6)

| Language | W1 Ingest (605 MiB) Base → Opt | W2 Signal (2M ev) Base → Opt | W3 Ledger (1M tx) Base → Opt | W4 Concurrent (4M ops) Base → Opt | W5 Edge Cold / Stripped / RSS | W6 Radix (1M px) Base → Opt | Compile (W3 Opt) Cold / Incr | Assurance Level | Primary Superpower |
|---|---|---|---|---|---|---|---|---|---|
| **C** (GCC 13.3) | 605.1 → **23.1 ms** | 18.6 → 17.5 ms | 11.8 → 10.1 ms | 51.4 → 6.3 ms | **0.79 ms** / 14 KiB / 1.08 MiB | 11.4 → 9.9 ms | **107 ms** / 99 ms | L1–L2 (ASan/UBSan) | Raw `mmap`+AVX2 ceiling & tiny builds |
| **Rust** (1.101.0) | 944.2 → 365.9 ms | 19.4 → 16.9 ms | 11.7 → **9.2 ms** | 39.8 → 6.3 ms | 1.27 ms / 278 KiB / 1.86 MiB | 10.4 → **9.1 ms** | 1,682 ms / 1,640 ms | L1–L3 (Borrow checker, Miri, Kani) | #1 W3 Ledger & W6 Radix + mature ecosystem |
| **Zig** (0.17.1) | 1,957.9 → 299.4 ms | 18.2 → **16.0 ms** | 11.4 → 10.3 ms | 51.4 → 5.6 ms | 1.26 ms / **6 KiB** / 1.58 MiB | 11.6 → 10.2 ms | 9,496 ms / 9,533 ms | L1–L2 (ReleaseSafe, comptime) | **#1 W2 Signal (16.0 ms)** & **6 KiB** edge binary |
| **C3** (0.8.7) | 561.9 → 304.1 ms | 17.6 → 16.1 ms | 11.1 → 11.0 ms | 54.5 → 4.8 ms | 1.22 ms / 15 KiB / 1.60 MiB | 10.8 → 10.0 ms | 1,394 ms / 1,398 ms | L1–L3 (`@require`/`@ensure` DbC) | Near-#1 W2 & W4 + C-ABI contracts |
| **Odin** (dev-2026-12) | 1,269.0 → 347.7 ms | 17.9 → 16.7 ms | 12.0 → 9.8 ms | 28.8 → 5.0 ms | 1.22 ms / 210 KiB / 1.82 MiB | 12.1 → 10.8 ms | 2,459 ms / 2,460 ms | L1–L2 (Bounds checks, `#soa`) | Strong W3 & W4 speed + clean data ergonomics |
| **PRPL** (1.0.0-alpha.8.6) | 3,392.7 → **32.4 ms** (**26.0 MiB**) | 30.8 → 17.8 ms (**0.16 MiB**) | 10.4 → **9.8 ms** (**Z3 PROVED**) | 4.9 → **3.6 ms** (**1,107 Mops/s**) | **0.80 ms** / 79 KiB / **0.18 MiB** | 16.0 → **12.0 ms** (`sort.radix_parallel`) | 2,708 ms / **13 ms** | **L1–L4** (Vendored Z3 `prove`, `mem.limit`, E017) | **#1 W4 (3.62 ms), #1 RSS (0.18 MiB), #2 W1 (32.4 ms / 18.7 GiB/s) & W3, Z3 proofs** |
| **Blood** (0.0.22) | 569.1 → 364.0 ms | 18.9 → 20.8 ms | 9.8 → 9.9 ms | 12.8 → 12.0 ms | 1.18 ms / 85 KiB / 1.56 MiB | 17.1 → 17.1 ms (64-bit `u64`) | 1,204 ms / **6 ms** | **L1–L3** (Typed effects, linear types, `--fuzz`) | **6 ms incremental rebuilds** + typed effects + `blood guide` |
| **Koru** (0.1.7) | *Blocked* (Zig 0.17 incompat) | *Blocked* | *Blocked* | *Blocked* | *Blocked* | *Blocked* | *Blocked* | L3 (Phantom obligations, continuations) | Explicit continuations (blocked on Zig 0.17) |
| **Rattle** (research) | *Blocked* (4–6h bootstrap) | *Blocked* | *Blocked* | *Blocked* | *Blocked* | *Blocked* | *Blocked* | **L4** (AnTT → x86-64 proof) | Machine-checked verification to x86-64 bytes |

## 2. Detailed Statistical Breakdown (Median, p95, Peak RSS)

### Workload 1 — 605.21 MiB NDJSON Ingestion (`4,200,000` lines, 10 runs)

| Language | Base / Opt Median (ms) | Opt p95 (ms) | Opt Throughput (MiB/s) | Base / Opt Peak RSS (MiB) |
|---|---:|---:|---:|---:|
| **C** | 605.11 / **23.09** | 28.00 | **26,206.3** | 1.45 / 606.38 |
| **PRPL** | 3,392.69 / **32.37** | 36.36 | **18,694.9** | **0.18 / 25.99** |
| **Zig** | 1,957.87 / 299.44 | 328.00 | 2,021.1 | 1.83 / 609.04 |
| **C3** | 561.89 / 304.10 | 309.99 | 1,990.2 | 1.65 / 606.60 |
| **Odin** | 1,268.98 / 347.71 | 375.50 | 1,740.5 | 606.94 / 607.11 |
| **Blood** | 569.07 / 364.00 | 374.09 | 1,662.7 | 606.80 / 607.24 |
| **Rust** | 944.15 / 365.94 | 389.60 | 1,653.8 | 1.91 / 607.08 |

### Workload 5 — Cold-Start & Edge Footprint (30 runs, `--shell=none`)

| Language | Base / Opt Cold (ms) | Opt p95 (ms) | Stripped Size (Opt) | `zstd -19` Size (Opt) | Peak RSS (Opt) |
|---|---:|---:|---:|---:|---:|
| **C** | 1.06 / **0.79** | **1.00** | 14 KiB | **2.0 KiB** | 1.08 MiB |
| **PRPL** | **0.78** / 0.80 | 1.11 | 79 KiB | 39.9 KiB | **0.18 MiB** |
| **Blood** | 1.34 / 1.18 | 1.63 | 85 KiB | 43.4 KiB | 1.56 MiB |
| **C3** | 1.11 / 1.22 | 1.50 | 15 KiB | 4.3 KiB | 1.60 MiB |
| **Odin** | 1.18 / 1.22 | 1.43 | 210 KiB | 87.6 KiB | 1.82 MiB |
| **Zig** | 1.34 / 1.26 | 1.64 | **6 KiB** | **2.0 KiB** | 1.58 MiB |
| **Rust** | 1.27 / 1.27 | 1.52 | 278 KiB | 127.9 KiB | 1.86 MiB |

### Workload 6 — 1000×1000 px Image Radix Sort (`1,000,000` 32-bit pixels, 10 runs)

| Language | Base / Opt Median (ms) | Opt p95 (ms) | Opt Throughput (Mpx/s) | Peak RSS (Opt) | Notes |
|---|---:|---:|---:|---:|---|
| **Rust** | 10.39 / **9.11** | **10.07** | **109.8** | 9.27 MiB | 32-bit `u32` (8 MiB working set) |
| **C** | 11.40 / 9.94 | 10.78 | 100.6 | **8.96 MiB** | 32-bit `u32` (8 MiB working set) |
| **C3** | 10.80 / 9.99 | 12.93 | 100.0 | 9.00 MiB | 32-bit `u32` (8 MiB working set) |
| **Zig** | 11.58 / 10.15 | 12.15 | 98.5 | 9.32 MiB | 32-bit `u32` (8 MiB working set) |
| **Odin** | 12.14 / 10.77 | 15.31 | 92.8 | 9.38 MiB | 32-bit `u32` (8 MiB working set) |
| **PRPL** | 15.96 / **11.95** | 13.37 | 83.7 | 15.38 MiB | 64-bit `int` + native `sort.radix_parallel` |
| **Blood** | 17.06 / 17.13 | 20.99 | 58.4 | 16.95 MiB | 64-bit `u64` (16 MiB working set) |

## 3. Visualizations

Open [`VISUALIZATIONS/report.html`](VISUALIZATIONS/report.html) for the interactive report.
You can also inspect each SVG chart directly:
* [`VISUALIZATIONS/perf_comparison.svg`](VISUALIZATIONS/perf_comparison.svg) — Baseline vs. Optimized normalized bars
* [`VISUALIZATIONS/memory_rss.svg`](VISUALIZATIONS/memory_rss.svg) — Peak RSS memory footprint comparison
* [`VISUALIZATIONS/radar_360.svg`](VISUALIZATIONS/radar_360.svg) — 360-degree radar across 6 pillars
* [`VISUALIZATIONS/pareto_frontier.svg`](VISUALIZATIONS/pareto_frontier.svg) — LLM cost vs. performance and assurance
* [`VISUALIZATIONS/wins_matrix.svg`](VISUALIZATIONS/wins_matrix.svg) — Winner heatmap by workload
