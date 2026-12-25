## Context

PRPL `v1.0.0-alpha.1` shipped and was archived under `openspec/changes/archive/2026-12-13-deliver-compiled-prpl/`. An independent review conducted against the locally packaged `alpha.1` candidate (`491479d3`, recorded in `openspec/changes/deliver-prpl-beta/review/`) audited the compiler, VM, C11 backend, runtime allocators, CLI tools, LSP/DAP, package manager, documentation portal, Browser WASM IDE, conformance fixtures, and release artifacts.

The review confirmed working foundations (bounded rings at constant 264 KiB RSS over 5M pushes, 3,612 live plain-HTTP server requests matching Go, 29 package MVS/lock tests passing, and a 3.57 s 14 MiB-capped 1 GiB typed scanner), while uncovering **38 concrete gaps (23 P0s, 14 P1s, 1 P2)** where programs silently returned wrong results, bypassed static checks, misreported assurance, leaked/overran memory, or failed cross-platform packaging. Subsequent work on `main` began mitigating parts of compiler performance and memory engine selection (unboxed C11 specialization, `--mem-engine tree|slab|heap`, scalar-yielding `for ... cap N` pthreads, and `bits.not/shl/shr/wrap_*` VM fixes), but **none of the 38 gaps are considered closed until qualified end-to-end by the 65-case acceptance suite (`B01a`–`B23a`) on a single candidate revision**.

## Goals / Non-Goals

**Goals:**
- Close **100% of all 23 P0, 14 P1, and 1 P2 gaps** from `review/beta-readiness.md` with independent positive, negative, and recovery tests.
- Maintain 100% MIT / Apache-2.0 / BSD / ISC license compliance (`cargo deny check` green) and zero runtime GC.
- Achieve **167/167 (100%)** reconciled conformance and byte-for-byte VM == native C11 parity across all 223 stdlib/builtin surface entries, physical units, refinements, Unicode, `std/http`, and `std/db`, with ASan/UBSan/LSan cleanliness.
- Guarantee zero silent data loss, zero false `PROVED`/`100%` assurance labels, zero bypassed memory/visibility/taint contracts, and zero stale provenance digests.
- Keep zero-config offline `@unit` test isolation (`E043`/`F007` + `testing.mock`) untouched while enabling real network, database, MCU, and GPU execution in `@integration`, `@e2e`, and production binaries.
- Keep embedded (`no_std`) and Browser WASM targets compiling cleanly with zero host-syscall bloat.

**Non-Goals:**
- Full HTTP/2 or HTTP/3 multiplexing in `beta` (HTTP/1.1 + TLS 1.2/1.3 covers production APIs and reverse-proxy deployments cleanly).
- ORM / query-builder abstractions in `std/db` (explicit parameterized SQL with compile-time `E016` taint checking is the PRPL design).
- Running hosted multi-tenant SaaS infrastructure for the package registry (a static Git/CDN index under `prpl.sndv.xyz/registry/` has zero server ops and cryptographic reproducibility).
- Averaging failed checks into a percentage readiness score (any failed or missing mandatory acceptance row holds the release).

## Architectural Decisions

### A. Language Soundness, Units, Refinements & Visibility (Gaps 01, 02, 03, 10, 20, 23, 24, 26)

1. **Unified Mutable Assignment & Control-Flow Type/Unit Checking (`prpl-check`):**
   - **Decision:** Enforce full declared-type and physical-unit compatibility in `crates/prpl-check/src/stmt_check.rs` for both direct assignment (`=`) and compound updates (`+=`, `-=`, `*=`, `/=`), including dead branches and across control flow. Emit `E010`/`E012` before execution.
   - **Rationale:** Closes Gap 23 where `let mut x: int = 1; x = "no"` and `let mut a: float<m> = 1.0<m>; a += 2.0<s>` passed `prpl check`.

2. **Uniform Named/Indirect Refinement Enforcement & Exact 64-Bit Bounds (`prpl-check`, `prpl-pir`, `prpl-backend-c11`):**
   - **Decision:** Resolve type aliases (`type Port = int(1, 65535)`) to their canonical refinement bounds in `prpl-check` and `crates/prpl-pir/src/lower/stmt.rs` across all 8 entry paths: direct/named `let`, reassignment, function parameter, function return, record field literal/update, imported symbol call, and JSON `as` cast. In `crates/prpl-backend-c11/c_src/std_data.c`, replace `double`-truncated range comparisons with exact `int64_t` comparisons (`lo <= v && v <= hi`).
   - **Rationale:** Closes Gap 01 (`Port = 70000` accepted in 6/8 paths and `2^53 + 1` bypassing `max = 2^53` on C11).

3. **Zero-Overhead `f64` Unit Erasure & Native Quantity Operations (`prpl-pir`, `prpl-backend-c11`):**
   - **Decision:** Keep physical unit checking strictly compile-time in `prpl-check`, preserve unit display metadata only where formatted/printed, and implement `PRPL_QUANTITY` arithmetic (`+`, `-`, `*`, `/`, `+=`, `-=`, comparisons) cleanly in `crates/prpl-backend-c11/src/emit_val/expr.rs` and `c_src/rt_collections.c` so `6.0<m> + 2.0<m>` evaluates to `8.0 m` (never `0`) while pure numeric inner loops erase to unboxed `double`.
   - **Rationale:** Closes Gap 24 and restores compliance with `specs/compiler-frontend-and-pir/spec.md`.

4. **Shared Pre-Bundle Static Gate (`prpl-cli`, `prpl-pkg`):**
   - **Decision:** Run the full multi-module static checker (including private visibility `E002`, capabilities `E015`, taint `E016`, and memory contracts `E045`/`E049`) on the resolved module graph **before** bundling, caching, or invoking VM/C11/WASM in `commands_build.rs` and `commands_core.rs`.
   - **Rationale:** Closes Gap 02 (`pkgs/private/main.prpl` rejected by `check` yet executed by `run`/`build`).

5. **Single Unicode & 24-Module Stdlib Source of Truth (`prpl-stdlib`, `prpl-vm`, `prpl-backend-c11`):**
   - **Decision:** Generate compact Unicode case-folding tables (Full case folding for `.upper()` / `.lower()`, matching `Straße` → `STRASSE`, `İ`, `Abé!`) into `rt_builtins.c` from the exact same Unicode version used by Rust `str::to_uppercase`/`to_lowercase`. Generate stdlib documentation, LSP completions, VM dispatch, and C11 dispatch coverage checks from one canonical 24-module catalog (`prpl-stdlib`), ensuring all 223 surface entries (including `map`, `set`, `buf`, `once`, `pool`, all 13 `std/bits` ops, `std/text.*`, `std/csv.parse`/`write`, `std/log` stderr + `trace_id`, `std/testing.run` `.exit`) match across VM and C11 or emit explicit unsupported-target diagnostics.
   - **Rationale:** Closes Gaps 03, 20, and 26.

### B. Memory Engines, Allocators, Concurrency & Distributed Faults (Gaps 11, 27, 29, 30, 31)

6. **End-to-End Memory Contract Resolution & Real `prpl profile` (`prpl-pkg`, `prpl-cli`, `prpl-backend-c11`):**
   - **Decision:** Pass the real resolved package + cluster memory manifest map from `commands_core.rs` into `prpl-pkg::contracts` across ALL 6 CLI commands (`check`, `run --vm`, `build`, `run`, `test`, `profile`) and `publish`. Embed the selected backend (`tree`/`slab`/`fixed_slab`/`auto`) and hard budget ceiling into the compiled binary's startup config so different `cluster.toml` policies produce distinct binaries and enforce `E045`/`E049`. Replace the simulated allocator in `commands_pkg_ops.rs` (`prpl profile`) with actual runtime owner event counters (labeled `observed`) while separating any static upper-bound estimate (`estimated`).
   - **Rationale:** Closes Gap 29.

7. **Budget-Strict Slab Reload & Bounded Tree Page Reuse (`runtime/c11/prpl_slab.c`, `runtime/c11/prpl_tree.c`):**
   - **Decision:**
     - In `prpl_slab.c`: before reloading a paused region, reserve required live bytes by evicting cold non-pinned regions first; if headroom cannot be freed under budget, fail cleanly with a typed `MemoryError` without leaving partial state or doubling live bytes (`256 → 512`). Handle `ftruncate` return value explicitly to eliminate GCC warnings.
     - In `prpl_tree.c`: retain a bounded free-page pool (high-water cap + `munmap`/return of excess pages on reset) and reset active cursors in O(1)/bounded work so 10,000 equal batches plateau in retained pages instead of growing linearly (`4 → 61`).
   - **Rationale:** Closes Gaps 30 and 31.

8. **Pre-Allocation `mem.limit`, General `cap N` Concurrency & OTLP Export (`prpl-backend-c11`, `prpl-vm`, `prpl-telemetry`):**
   - **Decision:**
     - Charge `mem.limit` **before** calling `malloc`/`mmap` on both C11 (`rt_ops.c`) and VM so allocations exceeding the ceiling trap deterministically with `F006` without 8×–24× native RSS or 113 MiB VM overruns.
     - Extend C11 `for ... cap N` beyond unboxed scalar calls to general bodies using a bounded work-stealing thread pool with deterministic input-order commit, error cancellation (stopping pending tasks immediately on first failure), and bounded result buffering.
     - Emit valid OTLP `ExportTraceServiceRequest` camelCase JSON (`resourceSpans`, `scopeSpans`, `traceId`, `spanId`, `parentSpanId`, `startTimeUnixNano`) over buffered non-blocking HTTP/JSONL with explicit dropped-span counters, verified against a live loopback OTLP receiver.
   - **Rationale:** Closes Gap 11.

9. **Non-Silent I/O & Distributed `@stage` Failure Propagation (`rt_ops.c`, `std_system.c`, `benchmarks/jq_1gb/`):**
   - **Decision:** Propagate file-open / read I/O errors out of `read_lines`/`read_chunks` (never returning exit 0 with 0 records on absent files). Bound `@stage` RPC retries with an explicit configurable deadline and propagate transport/worker failure as a typed `StageError` / nonzero exit instead of substituting zero totals; persist durable per-batch checkpoints with idempotent replay keys.
   - **Rationale:** Closes Gap 27.

### C. RFC 8259 JSON, Streaming Boundaries & Honest Benchmarks (Gaps 08, 14, 25, 28)

10. **Strict RFC 8259 Native JSON Decoder & Arbitrary-Length NDJSON Framing (`c_src/std_data.c`, `c_src/rt_ops.c`, `examples/prpl_jq/`):**
    - **Decision:**
      - Implement full RFC 8259 string/key unescaping in `std_data.c` (`\uXXXX` including UTF-16 surrogate pairs `\uD83D\uDE42` → UTF-8 `🙂`), reject trailing non-whitespace tokens after a root JSON value, and enforce required record fields on typed `as` casts (failing with cast error instead of synthesizing `"null"`).
      - Buffer incomplete NDJSON lines across 256 KiB chunk reads (growing dynamically up to configured max record size or returning an explicit record-too-large error) so lines > 262,145 bytes are never split mid-record and silently dropped.
      - Update `examples/prpl_jq/main.prpl` to exit non-zero (`5`) on malformed/truncated JSON and unsupported filter expressions rather than returning exit `0` / `null`.
    - **Rationale:** Closes Gaps 08 and 25.

11. **Incremental Per-Unit Compilation & Hot-Loop/Regex/Query Optimization (`prpl-cli`, `prpl-backend-c11`, `prpl-stdlib`):**
    - **Decision:**
      - Replace full-TU cache keys in `crates/prpl-backend-c11/src/cas_cache.rs#L17` with per-module / per-function object compilation (`.o` artifacts cached by alpha-normalized PIR digest + precompiled runtime archive) targeting changed-constant rebuild median `<= 150 ms` (down from `706 ms`) with cached unchanged-unit `.o` hit counts asserted.
      - Optimize `std/regex` DFA fast-path + SIMD literal prefilter targeting `prpl-grep` regex within `<= 2.0×` of `/usr/bin/rg` on the pinned regex corpus (down from `18.8×–27.1×`), optimize `prpl-jq` compound filter execution targeting `<= 2.0×` of `jq` on the 32 MiB filter corpus (down from `11.6×`), and expand unboxed lowering to cover remaining hot compute loops.
      - Remove the hardcoded `22,000 ms` Rust build constant in `benchmarks/grep_rg/run_benchmark.sh#L211`, separate VM vs LLVM suites cleanly in `crates/prpl-backend-llvm/benches/tier2_simd_bench.rs`, and require every published benchmark JSON to record the exact tested binary SHA-256, command, corpus hash, and oracle-verified output equality.
    - **Rationale:** Closes Gaps 14 and 28.

### D. Honest Verification, Testing, Tooling, Publishing & DAP (Gaps 04, 05, 06, 12, 18, 21, 32, 33, 34, 35, 36, 37, 38)

12. **Honest Proof States, Baseline-Checked Mutation & Child Coverage Propagation (`prpl-wasm-web`, `prpl-test`, `prpl-cli`):**
    - **Decision:** Define an explicit 5-state verification enum (`PROVED`, `REFUTED`, `SAMPLED`, `UNKNOWN`, `UNMEASURED`) shared across CLI JSON, Browser IDE UI, and Playwright tests; Browser VM 32-trial checks MUST display `SAMPLED` (never `PROVED`). In `prpl-test/src/mutate.rs`, run the unmutated baseline test suite first and abort non-zero if baseline fails; report `UNMEASURED` / non-zero exit when eligible mutant count is `0` (never `100%`); instrument `testing.run("child.prpl")` subprocesses with a shared coverage/mutant propagation channel and align result schema to `.exit`.
    - **Rationale:** Closes Gaps 04 and 38.

13. **Strict `prpl test` Selectors, Workspace Lock Discovery, Atomic `prpl publish` & Safe `prpl spell` (`prpl-cli`, `prpl-pkg`, `prpl-spell`, `prpl-lsp`):**
    - **Decision:**
      - Reject unknown `--tier` values and empty required tiers (`--ci --tier e2e` with 0 tests) with non-zero exit; print only the actually executed engine; expose `--seed` and `--count` on `prpl test --fuzz`; reject `prpl doc` on 0 doc tests; run snapshot update tests in temp dirs so tracked files never get dirtied.
      - Walk ancestor directories to locate workspace root `prpl.lock` during `prpl build --frozen --offline` regardless of CWD.
      - Fix `prpl init` to include `[[package.authors]]`, import production `greet` into `main_test.prpl` (zero duplicate `E054`), and cover production statements.
      - Stage `prpl publish` archives in a temp directory using manifest include/exclude rules (excluding local binaries and `.gitignore`), require signature verification **before** atomic rename, and forbid overwriting an existing published version with modified bytes.
      - In `prpl-spell`, check lexical scope bindings before applying any `--fix` identifier rename (refusing collisions atomically), return non-zero on missing paths, and load `pkg.toml` `[spell]` (`dictionary_file`, `extra_words`, `ignore`, `forbidden_words`, inline suppressions) through one shared config loader used by both CLI and `prpl-lsp`.
    - **Rationale:** Closes Gaps 05, 06, 33, 34, 35, and 36.

14. **True Suspended-State VM DAP & Native C11 DWARF Debugging (`prpl-vm`, `prpl-backend-c11`, `prpl-lsp`):**
    - **Decision:** Refactor `crates/prpl-lsp/src/dap.rs#L166` to step statement-by-statement on a live paused VM frame (stopping **before** executing the breakpointed line so future variables and side effects remain pending). Emit `#line <prpl_line> "<prpl_file>"` in `prpl-backend-c11` under `prpl build -g`, populate accurate source lines on native runtime faults (`F002`/`F003`/`F005` never `line 0`), and bridge `"mode": "native"` in `dap_native.rs` using `gdb --interpreter=mi3` on Linux/Windows and `lldb-dap` on macOS ARM64 with guaranteed child cleanup on disconnect.
    - **Rationale:** Closes Gaps 12 and 37 (plus Beta pillar 5).

### E. Real Services, Multi-OS Releases, Hardware HIL, Portal UX & External Validation (Gaps 07, 09, 13, 15, 16, 17, 18, 19, 22, 32)

15. **Live `std/http` TLS & `std/db` Drivers with Reconciled `E016` Taint Diagnostics (`prpl-stdlib`, `prpl-check`, `prpl-vm`, `prpl-backend-c11`):**
    - **Decision:** Standardize taint errors on **`E016`** everywhere (resolving the `E040` coverage-code collision identified in Gap 09). Remove all synthetic `200 ok` / `[{ id: 1 }]` stubs in `crates/prpl-backend-c11/c_src/std_system.c#L233`; back `std/http` with `rustls` (VM) and conditionally-linked **mbedTLS 3.x** (Apache-2.0, TLS 1.2 + TLS 1.3, compiled and linked ONLY when `std/http` is imported); unify TLS config to explicit `{ cert_path, key_path }` with optional `{ cert_pem, key_pem }` inline keys clearly distinguished. Back `std/db` with bundled `rusqlite` (VM) + conditionally-linked `sqlite3.c` (C11) + pure-Rust/C11 PostgreSQL v3 extended-query protocol (mandatory live Postgres verification in `@integration`).
    - **Rationale:** Closes Gap 09 (plus Beta pillars 1 & 2).

16. **Atomic Cross-Platform Releases, Fixed macOS Build & Single-Candidate Provenance (`prpl-backend-c11`, `scripts/package_release.sh`, `scripts/install.{sh,ps1}`):**
    - **Decision:** Decouple HTTP runtime compilation from non-HTTP programs, fix missing `<strings.h>` / `strncasecmp` on `macos-aarch64`, stage outputs atomically (zero 0-byte leftovers on error), pin the 4 release triples explicitly (`x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `aarch64-apple-darwin` aliased `macos-arm64`↔`macos-aarch64`, and `x86_64-pc-windows-gnu`), package all three executables (`prpl`, `prpl-grep`, `prpl-jq`) in every target tarball, verify rollback-safe `install.sh` / `install.ps1`, and generate `SHA256SUMS.txt` + SBOM + SLSA provenance **last** against every final archive (including `wasm-bundle.tar.gz`) in a single candidate pass.
    - **Rationale:** Closes Gaps 15, 22, and 32 (plus Beta pillar 3).

17. **Portal Mobile/Accessibility Overhaul, Chapter 5 Repair & 9-Step Settlement Journey (`docs/`, `scripts/build_pages.py`, `web/`):**
    - **Decision:** Preserve `@e2e` metadata and CSV fixture mounting in Chapter 5 HTML + Browser IDE and click-test all 11 chapter IDE links in `e2e_playwright.mjs`. Redesign portal CSS/HTML for mobile-first collapse (`<details>` / drawer nav), single `<h1>` per page, `<a class="skip-link" href="#main-content">`, responsive tables/code blocks with zero horizontal overflow at 320 px and 390 px, and stacked/tabbed mobile IDE controls. Author the 9-step evolving settlement journey (`examples/settlement_journey/`) linking learn → install → package → ingest → bound memory → checkpoint → HTTPS/SQLite serve → debug → SemVer upgrade.
    - **Rationale:** Closes Gaps 07, 13, and 19.

18. **Hardware HIL, Static `sndv.xyz` Registry & External Validation (`prpl-backend-gpu`, `prpl-pkg`, `benchmarks/`):**
    - **Decision:** Provide concrete board examples & linker scripts for all 7 declared MCU presets (`esp32c3`, `esp32c6`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`, `ch32v307`), explicitly separating emulation receipts from physical HIL runs. Standardize GPU verification on exact integer parity, `|gpu - cpu| <= 1e-6` float tolerance, NaN parity, and explicit software-fallback flagging. Ship signed `https://prpl.sndv.xyz/registry/` with documented signing identity and key rotation. Run real pinned 1B-model evaluations (`B-PER-2`, including unseen tasks beyond the 4 templates) and the 5-learner usability study (`B-PER-1`, strictly after Chapter 5 repair).
    - **Rationale:** Closes Gaps 15, 16, 17, and 18 (plus Beta pillars 4, 5, 6).

### F. Alpha.3 typed route and benchmark

Preserve the record name, ordered type arguments and substituted fields through type checking.
Share the applied type representation when copying checker environments.
Keep value parameters on their existing path.
Use the same typed PRPL source for browser preview, command-line tests and the native server.
Pass a fixed path and precomputed body to two C11 workers so they never enter the PRPL heap.
Only the Linux build listens, and only on IPv4 loopback.

Use PRPL proofs for integer and Boolean properties and test their sensitivity with counterexamples.
Check queue arithmetic with two solvers and bounded C behavior with CBMC.
Keep wire behavior, resource measurements and browser interactions as separate empirical checks.
Render the chart and both silent videos from the same verified report and portal styles.
Track the candidate and operational limits in `benchmarks/http_ping/REVIEW.md`.

## Risks / Trade-offs

- **Scope expansion from 21 tasks to full 38-gap remediation + 65-case acceptance suite** → Mitigation: Organize `tasks.md` into 7 strict priority phases so all 23 P0 correctness/soundness/integrity blockers are resolved and verified **before** new services, multi-OS packaging, and external studies.
- **Binary size growth if Unicode tables, TLS, or SQLite link unconditionally** → Mitigation: Link TLS and SQLite ONLY when `std/http` or `std/db` is imported, and keep Unicode case tables compact (compressed BMP/SMP delta table < 12 KiB) so `prpl-grep` and `prpl-jq` stay under 300 KiB stripped and MCU `no_std` binaries remain untouched.
- **Cross-compiling vendored Z3 (`z3-sys`) for macOS/Windows/ARM64** → Mitigation: Isolate Z3 cross-toolchain flags in `scripts/cross_build.sh`, smoke-test `linux-aarch64` under `qemu-aarch64-static`, and document/run host-native macOS builds where Apple SDK headers are required.
- **Hardware-in-the-loop (MCU/GPU) and human learner studies require physical hardware/participants** → Mitigation: Split offline build/symbol/SPIR-V/oracle gates from explicit physical `--hil` and study receipts, and never treat an unmeasured or blocked lab run as passed (`review/acceptance-suite.md#L195-L198`).
- **Mutation and coverage gate regressions when touching compiler core** → Mitigation: Run targeted crate tests + `cargo mutants --in-diff` per phase and enforce `>= 85%` line / `>= 80%` branch coverage on frontend/checker/PIR plus `>= 80%` critical Rust & Mull mutation floors (`100%` on HTTP/HTTPS service examples).

### Alpha.4 memory reuse spike

A reusable block would belong to a runtime memory boundary. Borrowers acquire a lease for a capacity and alignment. The runtime can return the storage to the pool after the last lease ends. A generation counter would reject stale leases after reuse. Clearing on acquisition would prevent observations of the previous contents. Reserved pool capacity must count toward the enclosing memory budget even between leases.

Compare same-size reuse, mixed sizes, fragmentation, and repeated exhaustion against each existing allocator. Measure peak resident bytes, reserved and live bytes, allocation latency, and retained capacity after recovery. Test escaped references and isolated workers before deciding whether a block can cross a worker boundary. Alpha.4 keeps the allocator API stable while this design is evaluated.

## Alpha.5 release preparation

Prepare the Docker image and vendored Z3 outside the gate. Bind each dependency to its inputs and bytes.
Use two empty Cargo directories concurrently. Compare both compiler hashes and archives before running the candidate.
Prequalify the complete Rust diff on clean main. Authenticate the results with a dedicated local key outside the checkout.
The release checks the exact commit and tree before accepting those results. Keep actual push hooks active.
This supersedes inline release mutation execution and release-owned toolchain construction.
Report preparation separately. Only a complete eleven-stage run qualifies the 30-minute objective.

Keep Rust incremental data inside each worker's temporary target. Discard it when the campaign ends.
Reduce debug information for mutation tests only. Preserve assertions, overflow checks and all test selectors.
Bound nested jobs and prioritize quick checks before costly process tests. Keep the existing first-failure rule.
Compare both runners on the same inputs. Require identical baseline tests, mutation names and classifications.

Use prior failures to schedule one test target first. Run it against the current worker's mutated source.
Only a current nextest failure for the exact predicted test can end that mutation early.
Every other result returns to the ordinary package suite. Keep the unmodified baseline and native cache controls intact.
Report long cases separately without removing them from the campaign.

### Spike: Pure-C11 `simdjson`-Style Structural JSON & Multi-Literal SIMD Regex

- **Structural JSON parser (`json.parse`, `read_json`, `read_jsonl`):** Spike a zero-dependency pure-C11 Stage-1 64-byte AVX-512/AVX2/NEON structural bitmask indexer (`"`, `\`, `{`, `}`, `[`, `]`, `:`, `,`) with carryless-multiply string-masking and on-demand field skipping. Target `>= 2.0 GiB/s` DOM/on-demand JSON parsing without C++ dependencies while keeping exact parity with `serde_json` and `json_decimal.c`.
- **Multi-literal SIMD regex prefilter (`std/regex`):** Spike a 16-byte SIMD Teddy / Aho-Corasick multi-literal prefilter for top-level alternations (`foo|bar|baz`) ahead of the bounded Lazy DFA, complementing the single-literal `prpl_memchr_simd` prefilter and `prpl_rx_jump_prefix` landed in `v1.0.0-alpha.8.6`.
