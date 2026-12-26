# Honest Production-Grade Assessment — `lang-bench-360`

No single language wins every workload.
This benchmark exposes clear wins and real failure modes for all 9 languages.

---

## 1. CI, Testing & Assurance Depth by Level (L1–L4)

| Assurance Level | Undisputed Leader(s) | Runner-Up | Honest Breakdown |
|---|---|---|---|
| **L1 — Unit & Integration Testing** | **Rust**, **Blood**, **PRPL** | Zig, C3 | Rust (`cargo test`), Blood (`blood test`), and PRPL (`prpl test`) ship zero-config inline `test` blocks. C and Odin rely on external harnesses. |
| **L2 — Property, Fuzzing & Sanitizers** | **Blood**, **Rust** | C/Clang | Blood integrates `--fuzz`, `--seed`, `--replay`, `--asan`, `--tsan`, and `--ubsan` inside `blood test`. Rust matches via `cargo-fuzz`, Miri, and sanitizers. |
| **L3 — Compile-Time Contracts, Effects & Capabilities** | **PRPL**, **Blood** | C3, Rust | PRPL checks capabilities (`E015`), `mem.limit`, and complexity (`E017`) at compile time. Blood checks algebraic effects and linear ownership. C3 checks `@require`/`@ensure` and stack caps. |
| **L4 — Formal Verification / Model Checking** | **Rattle** (research), **PRPL** (usable today) | Rust (Kani) | Rattle proves AnTT specs down to x86-64 bytes, but needs a 4–6h bootstrap. PRPL discharges Z3 SMT `prove` blocks in 84 ms out of the box. |

---

## 2. Human, Agent & Co-Design Ergonomics

| Language | Human Ergonomics | Agent Ergonomics | Co-Design (Human Intent → Agent Impl) |
|---|---|---|---|
| **Blood** | **8.6/10** — Clean syntax, explicit `needs`/`fails`, built-in profiler. | **9.2/10 (Winner)** — `blood guide` is built for LLMs. 4/5 workloads passed on pass 1 with 6 ms rebuilds. | **9.0/10** — Humans review `needs`/`fails` and `@budget` while agents write bodies. |
| **PRPL** | **8.4/10** — Readable syntax and clear `Fix:` diagnostics. | **8.2/10** — `E015`/`E017`/`E030` self-heal fast. Strict complexity limits added 2 refactors. | **9.5/10 (Winner)** — Humans approve `pkg.toml`, `mem.limit`, and Z3 `prove` blocks. The compiler blocks violations. |
| **Rust** | **7.6/10** — Steep lifetime curve, strong diagnostics. | **8.8/10** — 10/10 passed on iteration 1. LTO builds take 1.6–2.0 s. | **8.5/10** — Strong types aid review. `unsafe` blocks still need manual audit. |
| **Odin** | **8.5/10** — Simple C-like syntax, `#soa`, clean `core:` stdlib. | **8.6/10** — 8/10 passed on iteration 1. One `core:os` signature shift. | **6.5/10** — Few compile-time contracts. Reviewers must audit full bodies. |
| **C3** | **8.2/10** — Familiar to C engineers with slices and DbC. | **7.8/10** — Clear errors. Caught a real 96 KiB stack hazard early. | **7.5/10** — `@require`/`@ensure` contracts document function boundaries cleanly. |
| **Zig** | **7.5/10** — Strong allocators and comptime, high stdlib churn. | **6.8/10** — Zig `0.17.1` broke `@cImport`, `GPA`, and `Mutex`. Needed 3 iterations. | **7.0/10** — Explicit allocators and `Io` aid audits. No formal contracts. |
| **C** | **6.2/10** — Simple syntax, zero memory safety guardrails. | **9.0/10** — 10/10 passed on iteration 1 in 50–100 ms. | **4.0/10** — No machine-checked intent. Humans must catch every bounds bug. |
| **Koru** | **6.0/10** — Novel continuations, brittle toolchain. | **4.5/10** — Blocked by Zig 0.15 to 0.17 breakage. | **7.5/10 (Concept)** — Phantom obligations look strong once stabilized. |
| **Rattle** | **5.5/10** — AnTT proofs need formal-methods expertise. | **5.0/10** — 4–6h bootstrap blocks normal agent loops. | **9.8/10 (Concept)** — Proved x86-64 binaries from specs is the north star. |

---

## 3. Candid Production Verdict: Strengths, Failure Modes & Where to Deploy

### C (GCC 13.3 / Clang 18.1)
* **Strengths:** Highest raw speed on `mmap` + AVX2 (32.2 GiB/s in W1). Ships 14 KiB binaries in 50–100 ms.
* **Failure Modes:** Zero memory safety, zero overflow protection, and no capability system. One pointer typo is a CVE.
* **Deploy / Never Deploy:** Use in tiny kernels, FFI shims, and SIMD hot loops with fuzzing. Avoid for untrusted parsers without sandboxing.

### Rust (1.101.0)
* **Strengths:** Won W3 Ledger outright (**8.38 ms / 119.3 Mtx/s**, zero `unsafe`). Top tier in W2/W4 with a mature ecosystem.
* **Failure Modes:** Largest binaries (278–336 KiB stripped) and slowest compiled cold start (1.28 ms). Single-file LTO builds take 1.6–2.0 s.
* **Deploy / Never Deploy:** Default production pick for network services, databases, and security systems. Avoid only under sub-20 KiB edge size caps.

### Zig (0.17.1)
* **Strengths:** **5 KiB** stripped edge binary (2.2 KiB `zstd`). Top-3 speed across W1–W4 with native `@Vector` SIMD.
* **Failure Modes:** Heavy stdlib churn across minor versions (`0.15` to `0.17` broke Koru). First `-lc` cold builds take 9–12 s.
* **Deploy / Never Deploy:** Great for cross-compiled C toolchains and tiny edge binaries if you pin Zig. Avoid when teams expect stable upgrades.

### C3 (0.8.7)
* **Strengths:** Won W2 Signal (**15.58 ms**) and W4 Concurrent KV (**4.73 ms / 845.7 Mops/s**). Ships 14 KiB binaries with DbC contracts.
* **Failure Modes:** Small ecosystem, pre-1.0 tooling, and manual memory management.
* **Deploy / Never Deploy:** Strong fit for C teams modernizing modules with zero FFI friction. Too early for large multi-team services.

### Odin (dev-2026-12)
* **Strengths:** Nearly tied #1 in W4 (**4.76 ms / 840.9 Mops/s**). Fast onboarding and clean data-oriented ergonomics.
* **Failure Modes:** Rolling nightly API shifts, no borrow checker, and 210–279 KiB binaries.
* **Deploy / Never Deploy:** Great for game engines, simulations, and desktop tools. Avoid for untrusted protocol parsers.

### PRPL (`1.0.0-alpha.8.6`)
* **Strengths (Verified Wins):**
  1. **#1 W1 Streaming NDJSON (`27.67 ms` / `21,872 MiB/s`, `1.75 MiB` RSS).** Beats C (`27.91 ms`) while using **347× less RAM** (`1.75 MiB` vs `606.45 MiB`).
  2. **#1 W4 Concurrent KV (`3.82 ms` / `1,046.6 Mops/s`)** across 8 pthreads, with `4.81 ms` baseline and `0.26 MiB` RSS.
  3. **#1 W5 Cold Start (`0.76 ms`) and #1 Lowest RSS (`0.25–0.30 MiB`)** across W2–W5.
  4. **#2 W3 Ledger (`8.89 ms` / `112.4 Mtx/s`)** beats C (`9.63 ms`), Zig (`9.64 ms`), Odin (`10.14 ms`), C3 (`10.20 ms`), and Blood (`10.66 ms`). Z3 SMT proves invariants in `82 ms`.
  5. **W2 Signal (`16.27 ms` / `0.25 MiB` RSS)** beats Zig (`16.63 ms`), C (`16.70 ms`), Rust (`16.97 ms`), and Blood (`19.09 ms`).
  6. **W6 Image Radix Sort (`9.94 ms` / `100.6 Mpx/s`)** ties C3 (`9.94 ms`) and beats Odin (`10.14 ms`) and Blood (`16.25 ms`). Includes `std/sort` and `std/search` on all backends with **12–15 ms incremental builds**.
* **Failure Modes (Honest Weaknesses):**
  1. **W6 Image Radix RSS (`15.00 MiB` vs C/Rust `9.1–9.4 MiB`).** PRPL `int` is 64-bit (`16 MiB` working set vs `8 MiB` `u32`).
  2. **Cold compile times (`1.5–10.4 s`):** First-time native builds lag C (`63–294 ms`) and Blood (`1.2 s`).
  3. **Alpha ecosystem:** Early package catalog. Strict `E017` caps need small helper functions.
* **Deploy / Never Deploy:** Strong for memory-capped edge services, streaming ETL, concurrent pipelines, and AI-authored safety logic. Avoid today when you need a large third-party ecosystem or sub-100 ms cold builds.

### Blood (`0.0.22`)
* **Strengths:** Biggest surprise of the suite. Delivered C/Rust speed (9.66 ms W3, 1,585 MiB/s W1) and **6–8 ms incremental builds**.
  Ships typed effects, linear ownership, built-in fuzzing, and `blood guide`.
* **Failure Modes:** Early `0.0.22` compiler and tiny third-party ecosystem. Not yet battle-tested in long-lived production systems.
* **Deploy / Never Deploy:** Great for R&D, internal CLIs, and agent prototyping. Wait for 1.0 before mission-critical infrastructure.

### Koru (`0.1.7`)
* **Strengths:** Promising event-continuation and phantom-obligation model for signal pipelines.
* **Failure Modes:** Coupled to Zig's shifting stdlib. `@korulang/koru` `0.1.7` fails on Zig `0.17.1`.
* **Deploy / Never Deploy:** Research only until Koru decouples from Zig stdlib churn.

### Rattle (`anthropics/rattle`)
* **Strengths:** Deepest L4 formal verification design (AnTT proofs down to x86-64 machine bytes).
* **Failure Modes:** Unmaintained research preview, Linux x86-64 only, zero prebuilt binaries, and 4–6h bootstrap.
* **Deploy / Never Deploy:** Study its proof architecture only. Never deploy in production.

---

## 4. "When to Pick X Over Y" Quick Decision Guide

* **Maximum throughput and proven production safety today?** → **Rust** (or **C** for tiny SIMD shims).
* **Sub-10 KiB edge binaries and native SIMD?** → **Zig** (pin the version).
* **C-level speed with DbC contracts?** → **C3** (or **Odin** for data-oriented sims).
* **Under 1 MiB RSS, sub-millisecond cold start, capabilities, and built-in Z3 proofs?** → **PRPL**.
* **C-class speed, algebraic effects, 6 ms incremental rebuilds, and top agent workflow?** → **Blood**.
* **End-to-end machine-code verification research?** → **Rattle** (study only).
