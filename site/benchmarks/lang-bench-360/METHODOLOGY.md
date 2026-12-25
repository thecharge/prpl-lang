# Methodology — `lang-bench-360`

This document records the hardware, Docker toolchains, workloads, and verification rules.
It covers all 9 languages in the 360-degree systems evaluation.

## 1. Execution Environment & Hardware

All builds, checks, and benchmarks ran inside Docker (`prpl-lang-bench-360:latest` on `ubuntu:24.04`).
The host OS stayed untouched.
Run [`reproduce.sh`](reproduce.sh) to repeat the full suite.

| Parameter | Value |
|---|---|
| **CPU** | AMD Ryzen 7 PRO 8840HS w/ Radeon 780M Graphics (8 cores / 16 threads, x86-64, AVX2 + AVX-512) |
| **Memory** | 57.9 GiB RAM |
| **Host Kernel** | Linux `6.17.0-1033-oem` (x86_64) |
| **Container OS** | Ubuntu 24.04 LTS (`glibc 2.39`) |
| **CPU Pinning** | `taskset -c 0-7` on every benchmark invocation |
| **Timing Harness** | `hyperfine 2.0.0` (`--shell=none`, warmup + 10 runs for W1–W4, warmup 5 + 30 runs for W5) |
| **Memory Harness** | `/usr/bin/time -v` (`Maximum resident set size (kbytes)`) |
| **Binary Size** | `strip --strip-all` + `zstd -19` |

## 2. Zero-Version-Pinning Toolchain Matrix

Neither [`Dockerfile`](Dockerfile) nor [`reproduce.sh`](reproduce.sh) pins stale language versions.
Each toolchain resolves dynamically at build time.
The active PRPL release binary mounts at runtime and logs into [`results.json`](results.json).

| # | Language | Dynamically Resolved Toolchain | Execution Status |
|---|---|---|---|
| 1 | **C** | `gcc (Ubuntu 13.3.0-6ubuntu2~24.04.2) 13.3.0` (+ `clang 18.1.3`) | Verified (12/12 binaries) |
| 2 | **Rust** | `rustc 1.101.0 (4fe83d837 2026-12-22)` (stable) | Verified (12/12 binaries) |
| 3 | **Zig** | `zig 0.17.1` (latest stable via `ziglang.org/download/index.json`) | Verified (12/12 binaries) |
| 4 | **C3** | `c3c 0.8.7` (latest release via `c3lang/c3c`) | Verified (12/12 binaries) |
| 5 | **Odin** | `odin dev-2026-12-nightly:0cb00f8` (latest release via `odin-lang/Odin`) | Verified (12/12 binaries) |
| 6 | **PRPL** | Active release binary mounted into `/usr/local/bin/prpl` (`prpl 1.0.0-alpha.8.6`) | Verified (12/12 binaries + Z3 SMT proof) |
| 7 | **Blood** | `blood 0.0.22` (latest release via `anomalyco/blood`) | Verified (12/12 binaries) |
| 8 | **Koru** | `koruc 0.1.7` (latest `@korulang/koru` via npm) | **Blocked (Backend Incompatibility)** |
| 9 | **Rattle** | `anthropics/rattle` (source-only research preview) | **Blocked (Bootstrap Cost / No Binaries)** |

### Exact Documented Blockers (Zero Fabricated Numbers)

* **Koru (`koruc 0.1.7`):** Installed via `npm install -g @korulang/koru` and compiled `.kz` into `backend.zig`.
  Its generated Zig 0.15 code fails on latest stable Zig (`0.17.1`):
  ```text
  backend.zig:11271:30: error: root source file struct 'heap' has no member named 'GeneralPurposeAllocator'
  backend_output_emitted.zig:3633:36: error: discard of capture; omit it instead
  ```
  We do not pin an old Zig compiler to hide this break.
  Koru is marked blocked and reviewed honestly in [`HONEST_ASSESSMENT.md`](HONEST_ASSESSMENT.md).
* **Rattle (`anthropics/rattle`):** Ships zero prebuilt binaries on GitHub Releases.
  Its README states a 4 to 6 hour bootstrap on 12 cores and 32 GiB RAM.
  It is also marked unmaintained and not accepting contributions.
  Rattle is recorded as blocked for live timing and reviewed on its AnTT proof architecture.

## 3. Two-Phase Implementation Rule

Every executable language has two implementations per workload:
* **Phase A — Idiomatic Baseline:** Clean standard-library code with default release flags (`gcc -O2`, `rustc -O`, `zig -O ReleaseSafe`, `c3c -O2`, `odin -o:speed`, `prpl build`, `blood build --release --opt 2`).
* **Phase B — Unchained Optimization:** Native speedups such as `mmap`, AVX2, `@Vector`, SoA layouts, lock-free atomics, LTO, and `-march=native`.
  PRPL uses `--backend llvm --simd avx512 --mem-engine tree`.
  W5 uses size flags (`-Os`, `-Oz`, `ReleaseSmall`).

## 4. The 6 Production Workloads & Golden Verification

Every binary must match the reference C Baseline output string before timing starts.

1. **`w1_ingest` — High-Throughput Data Ingestion & Parsing:**
   * Dataset: 4,200,000-line deterministic NDJSON file (**605.21 MiB**, from [`harness/gen_data.py`](harness/gen_data.py)).
   * Task: Stream-parse records, filter by level/service/latency, and compute aggregates plus a 64-bit `mix64` XOR digest.
   * Golden (10k test fixture): `W1 total=10000 matched=1573 sum_lat=1152762 max_lat=1199 sum_bytes=52125136 hash=8f86b99bad1548cc`
2. **`w2_signal` — Stateful Signal & Telemetry Pipeline:**
   * Workload: 2,000,000 events across 16 sensors with sliding windows, Q16.16 EMA, token buckets, and a 4-state anomaly FSM.
   * Golden (100k test fixture): `W2 events=100000 alerts=1720 suppressed=0 transitions=19309 final_ema=8471 checksum=cc1d7a35e2fe2a1e`
3. **`w3_ledger` — Safety-Critical Protocol / Ledger Kernel:**
   * Workload: 1,000,000 transactions across 4,096 accounts with overflow, freeze, nonce replay, conservation, and hash-chain checks.
   * Formal check: PRPL discharges a vendored Z3 SMT `prove` block in 82 ms (3 obligations passed).
   * Golden (100k test fixture): `W3 txns=100000 accepted=55718 rejected=44282 supply=47895587 chain=5c3ab1299ec693c6`
4. **`w4_concurrent` — Concurrent / Multi-Core Systems Service:**
   * Workload: 8 threads run 4,000,000 mixed ops across 16 sharded KV partitions.
     Mix is 80% reads and 20% writes with 50% hot-key skew.
   * Concurrency: C, Rust, Zig, C3, and Odin use mutexes (Baseline) and lock-free atomics (Optimized).
     Blood uses `PoolTasks` and `Atomic<i64>`.
     PRPL uses isolated share-nothing `for ... cap 8` tasks.
   * Golden: `W4 threads=8 ops=4000000 reads=3198642 writes=801358 hits=3198642`
5. **`w5_edge` — Cold-Start & Edge Footprint:**
   * Workload: Standalone CLI computing a 64-bit FNV-1a digest and JSON output.
     Measured across 30 cold runs (`--shell=none`), stripped size, `zstd -19` size, and Peak RSS.
   * Golden: `{"workload":"W5","len":32,"fnv1a":"a7c256cd628190ac"}`
6. **`w6_radix` — 1000×1000 px Image Radix Sort:**
   * Workload: Generates 1,000,000 deterministic 32-bit pixels and sorts them with LSD radix sort.
     Baseline runs 4-pass 8-bit LSD radix sort; Optimized runs 3-pass 11-11-10-bit fused-histogram radix sort.
   * Golden (100k test fixture): `W6 pixels=100000 sorted=1 min=64324 mid=2157342294 max=4294954806 checksum=3797d9c32efc592c`
