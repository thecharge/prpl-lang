---
name: lang-bench-360
description: Run the configured 360-degree benchmark on every PRPL release.
---

# Release Mandate

Spawn an independent benchmarking subagent BEFORE publishing every new PRPL release.
Read the target language roster from `.agents/skills/lang-bench-360/languages.toml`.
Always benchmark PRPL using the current release candidate binary (`Cargo.toml` version).
Install and run all configured toolchains inside Docker.
Verify `./lang-bench-360/` and stage the Language Comparison section before tagging.
Publish through the release workflow only after the candidate passes all checks.

Check the compiler digest against the independently built CLI before reusing data.
Repeat measurements when compiler, dataset, roster, harness or workload inputs change.
Record every sample, the separate RSS measurement and both compile invocations.
Derive rank from the samples. A specific winner or timing must never decide acceptance.
Verify a changed winner, a tie and a restored report with `test_language_comparison.py`.
Check source links in Markdown and the rendered report against the same release tag.
Compare identical workloads and inputs before claiming a regression. Record the compiler and active worker count.
Record first build, rebuild and executable sizes for each applicable variant. Keep incompatible models unranked.

````markdown
# ROLE & OBJECTIVE
You are an independent systems-engineering benchmarking agent. Your mission is to install, learn, and execute an unbiased, 360-degree, head-to-head evaluation of **all languages in the roster** against a suite of real-world production workloads.

There is no "one size fits all" winner. Your goal is to build an honest, reproducible artifact that exposes **exactly where each language dominates and where it breaks down**—across raw performance, formal assurance, production readiness, human/agent ergonomics, and LLM token efficiency.

---

# TARGET LANGUAGES & SOURCES
Read the active language list from `.agents/skills/lang-bench-360/languages.toml` (so languages can be added or swapped on any release). Install and verify all configured toolchains inside Docker before writing benchmark code. Read each language's official docs, agent skills (if provided), and idioms. For **PRPL**, **ALWAYS** use the current release candidate binary being prepared for this release (never a stale prior release).

Every configured language must finish every workload in both modes. A missing result blocks publication.

---

# BENCHMARKING METHODOLOGY (STRICTLY UNBIASED)

## 1. Two-Phase Implementation Rule
Every language gets **two** recorded entries per workload to ensure fairness:
* **Phase A — Idiomatic Baseline:** Clean, readable, standard-library-first code that a competent engineer would write on day one.
* **Phase B — Unchained Optimization:** All language-native advantages are explicitly allowed and encouraged (SIMD, inline assembly, comptime specialization, proof-elided bounds checks, arena/custom allocators, zero-copy parsing, continuation/signal primitives, etc.). Show what each language can actually do when pushed to the wall.

## 2. The 360° Real-World Production Workload Suite
Do not use toy microbenchmarks (no Fibonacci). Implement a multi-domain suite designed so *different* languages have unfair advantages in different arenas:

1. **High-Throughput Data Ingestion & Parsing:** Stream-parse a 500MB+ structured log/telemetry dataset (JSON/NDJSON or binary frames), filter by complex predicates, and compute rolling aggregations. *(Tests: SIMD, memory layout, zero-copy, raw throughput).*
2. **Stateful Signal & Telemetry Pipeline:** Real-time anomaly detection using sliding windows, one-pole/leaky-integrator filters, rate-limiting (token bucket), and state transitions with strict resource cleanup. *(Tests: state machines, latency jitter).*
3. **Safety-Critical Protocol / Ledger Kernel:** A deterministic state machine (e.g., an order-matching engine or hash-chained metering ledger) with strict invariants (no overflow, no double-spend, bounded buffers, valid state transitions). *(Tests: Blood's model checking & refinement types, Rust's borrow checker, C3 contracts).*
4. **Concurrent / Multi-Core Systems Service:** A high-concurrency in-memory key-value or job-queue engine under mixed read/write contention with graceful shutdown. *(Tests: concurrency models, allocator contention, tail latency p99/p99.9).*
5. **Cold-Start & Edge Footprint:** Compile a self-contained CLI/WASM-ready utility (if supported) and measure cold start, binary size (stripped & compressed), and RSS memory floor.
6. **1000×1000 px Image Radix Sort:** Generate a deterministic 1,000,000-pixel (1000×1000 RGBA/32-bit) image and sort all pixels via LSD radix sort (Baseline: 4-pass 8-bit; Optimized: 3-pass 11-11-10-bit fused histogram) with sortedness and checksum verification. *(Tests: cache locality, histogram/scatter bandwidth, bounds-check elision).*

## 3. Verification & Harness Rules
* Build a single, automated, reproducible **Test & Benchmark Harness** (e.g., using `hyperfine`, `perf stat`, `/usr/bin/time -v`, and deterministic golden-output hash verification).
* Every implementation MUST pass identical correctness and edge-case test vectors before its performance numbers are accepted.
* Pin CPU affinity, warm up caches, run at least 10 iterations per benchmark, and report **median, p95, and variance** alongside hardware/OS specs.

---

# EVALUATION DIMENSIONS

Score and document every language across these 5 pillars:

1. **Raw Performance & Build Metrics:**
   * Execution time (Baseline vs. Optimized), Throughput (MB/s or ops/s), Peak RSS Memory, Binary Size, Cold Compile Time, and Incremental Rebuild Time.
2. **CI, Testing & Assurance Levels:**
   * Evaluate built-in tooling and real-world assurance depth across levels: **L1** (Unit/Integration), **L2** (Property/Fuzzing/Sanitizers), **L3** (Compile-time Contracts/Refinements/Effects), and **L4** (Model Checking / Formal Binary Verification).
   * Explicitly identify which language has the strongest CI/assurance story at each level.
3. **Human, Agent & Co-Design Ergonomics:**
   * **Human Ergonomics:** Readability, onboarding friction, error message clarity, debugging experience.
   * **Agent Ergonomics:** Compiler feedback loop quality, self-healing rate (how easily an LLM fixes its own errors from compiler diagnostics), spec/contract clarity.
   * **Co-Design Ergonomics:** How well a human can review/approve *intent* (types, contracts, effects) while an agent writes the *implementation*.
4. **LLM Cost & Efficiency Telemetry (Self-Logged):**
   * Track and report for each language: **Total wall-clock time**, **number of compile/fix iterations**, and **estimated input/output tokens** spent to reach a passing Baseline and a passing Optimized build.
5. **Honest Production-Grade Assessment:**
   * Do *not* just say "used in prod" or "pre-alpha." Break down the **actual strengths and failure modes in production**: ecosystem/FFI maturity, security/audit posture, maintainability, operational observability, and where you would (and would never) deploy it today.

---

# REQUIRED DELIVERABLES (THE ARTIFACT)

Produce a self-contained directory `./lang-bench-360/` containing:
1. **`METHODOLOGY.md`**: Full description of the hardware, toolchain versions, harness architecture, datasets, and verification framework.
2. **`RESULTS_TABLE.md`**: One unified **Master Performance & Capability Table** covering every configured language (Baseline vs. Optimized performance, memory, binary size, compile time, LLM tokens/iterations, assurance level, and primary superpower).
3. **`VISUALIZATIONS/`** (and an interactive `report.html` using Chart.js/D3/SVG):
   * **Normalized Performance Bar/Slope Charts** (Baseline vs. Optimized per workload).
   * **360° Strength Radar Charts** (Throughput, Safety/Assurance, Compile Speed, Agent Efficiency, Prod Readiness, Ergonomics).
   * **Pareto Frontier Scatter Plot:** *LLM Tokens & Time Spent* vs. *Optimized Performance / Assurance*.
   * **"Where Each Language Wins" Matrix:** A visual heatmap showing the undisputed winner(s) per scenario.
4. **`HONEST_ASSESSMENT.md`**: Deep-dive production verdict, CI/testing/assurance breakdown by level, and a candid "When to pick X over Y" decision guide.
5. **`reproduce.sh`**: A single script to re-run all builds, correctness checks, benchmarks, and chart generation.
````
