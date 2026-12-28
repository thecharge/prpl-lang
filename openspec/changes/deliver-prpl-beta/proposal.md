## Why

PRPL `v1.0.0-alpha.1` shipped the initial compiled language, CLI, Browser WASM-JIT IDE, 23 GoF design patterns, `prpl-grep`, `prpl-jq`, and live documentation at `https://prpl.sndv.xyz/`.

Before shipping `v1.0.0-beta.1`, an independent engineering, language-semantics, runtime, tooling, documentation, and release audit (`openspec/changes/deliver-prpl-beta/review/`, evaluated at revision `491479d3`) identified **38 concrete gaps (23 P0 release blockers, 14 P1 high-priority gaps, and 1 P2 journey gap)** alongside a **65-case acceptance suite (`B01a`–`B23a`)** and a **9-step evolving flagship settlement journey**.

To graduate PRPL from alpha to a genuinely trustworthy, production-ready `v1.0.0-beta.1`, this change expands Beta to close **all 38 independent review findings** first (language soundness, unit arithmetic, visibility boundaries, runtime memory contracts, data-ingestion integrity, honest verification/mutation/DAP/spell/publish tooling, and mobile/accessible portal UX) together with the six original Beta pillars (real `std/http` TLS, real `std/db` SQLite/PostgreSQL, multi-OS/arch prebuilt release tarballs, hardware-in-the-loop MCU & GPU validation, native C11 DWARF debugging + `sndv.xyz` static package index, and external `B-PER-1`/`B-PER-2` empirical studies).

> **Zero-shortcut policy:** Every P0 and P1 finding from `review/beta-readiness.md` remains open until verified against the packaged release candidate via independent positive, negative, and recovery receipts across `B01a`–`B23a`. Partial mitigations landed after `491479d3` (e.g., unboxed C11 specialization, runtime memory engine selection, and scalar-yielding `cap` pthreads) still require full acceptance qualification.

## What Changes

### Alpha.3 review increment

Bundle the type-only record checks, the fixed Linux loopback server and the Performance lab replay for review.
This increment adds three focused tasks inside the existing change.
Keep the general HTTP/TLS, full language soundness and release qualification requirements open.

### Track A — Independent Review Remediation (All 38 Gaps: 23 P0, 14 P1, 1 P2)

1. **Language Soundness, Refinements, Units, Visibility & Stdlib Parity (`compiler-frontend-and-pir`)** — *Gaps 01, 02, 03, 10, 20, 23, 24, 26*
   - Reject invalid mutable reassignments (types and physical units, including `+=`/`-=`) in `prpl-check` before execution.
   - Enforce named/indirect refinement bounds (`type Port = int(1, 65535)`) uniformly across bindings, reassignments, parameters, returns, record fields, imports, and `as` casts, using exact 64-bit `int64_t` range checks in C11 (eliminating IEEE-754 `double` precision truncation at $2^{53}+1$).
   - Fix native C11 physical unit arithmetic (`+`, `-`, `+=`, `-=`, reductions) so `6.0<m> + 2.0<m>` returns `8.0 m` (never `0`) with zero-overhead `f64` unit erasure.
   - Enforce package private visibility (`E002`), capabilities (`E015`), and taint (`E016`) before bundling/caching across ALL commands (`check`, `sec`, `run --vm`, `run`, `test`, `build`, `lsp`).
   - Unify Unicode case folding (`Straße` → `STRASSE`, `İ`, `Abé!`) across VM and native C11.
   - Close all 223-entry stdlib/builtin parity gaps (`std/text`, all 13 `std/bits` ops, `std/csv.parse`/`write`, `std/fs`, `std/os`, `std/probe`, `std/mem`, `std/log` stderr + `trace_id`, `std/regex.search_files`, `std/meta.git_rev`/`lock_sha256`, `std/testing.mock`/`run` `.exit` schema, standalone builtins, `ring`/`board` Level 3 `E018`) and establish a single-source-of-truth 24-module catalog (`map`/`set`/`buf`/`once`/`pool` documented and tested).
   - Reconcile all 7 failing frozen conformance fixtures to 167/167 (100%) conformance and zero unexplained stderr divergences across differential `run` replays.

2. **Memory Engines, Concurrency, OTel & Distributed Fault Integrity (`memory-and-execution-runtime`)** — *Gaps 11, 27, 29, 30, 31*
   - Wire `pkg.toml` + `cluster.toml` memory backend and spill contracts (`E045`, `E049`) through ALL commands (`check`, `run --vm`, `build`, `run`, `test`, `publish`, `profile`), producing distinct compiled backend binaries and replacing simulated `prpl profile` counts with real observed owner instrumentation.
   - Fix `runtime/c11/prpl_slab.c` reload pre-allocation budget reservation/eviction so reload never doubles live bytes (`256 → 512`) past configured budget; fix ignored `ftruncate` warning; verify ≥ 100,000 pressure events (p99/p99.9 pause).
   - Fix `runtime/c11/prpl_tree.c` reset page reuse so repeated equal batches plateau instead of growing linearly (`4 → 61` pages) across 10,000 resets.
   - Charge `mem.limit(...)` before allocation (closing 8×–24× native RSS overruns and VM 113 MiB traps), extend `for ... cap N` concurrency to general bodies with measured overlap and cancellation, and emit standard OTLP `ExportTraceServiceRequest` camelCase traces verified against a live collector with non-blocking drop accounting.
   - Eliminate silent exit-0 empty reports on absent input files, unavailable `@stage` workers, or midstream loss; enforce bounded deadlines, typed failure propagation, and idempotent checkpoint resume across local, 2-container, and 3-node runs.

3. **Data Ingestion, RFC 8259 JSON & CLI Tool Honesty (`data-ingestion-and-cli-tools`)** — *Gaps 08, 14, 25, 28*
   - Fix native C11 JSON decoder (`std_data.c`) and `prpl-jq`: decode `\uXXXX` and UTF-16 surrogate pairs in strings and object keys, reject trailing garbage (`{"s":"checkout"}x`), reject missing required fields (never stringify to `"null"`), stream records > 262,145 bytes without chunk-boundary silent drops, and exit non-zero on malformed/truncated JSON or unsupported filter syntax.
   - Remove the hardcoded `22,000 ms` fake Rust build time from `benchmarks/grep_rg/run_benchmark.sh`, reconcile contradictory binary-size claims, correct the misleading 14 MiB `jq` OOM framing (both PRPL and streaming `jq` succeed under `--memory=14m`), and enforce identical output bytes and candidate-bound receipts on every published benchmark.

4. **Verification, Mutation, Testing, Spelling, Workspace & Publishing Integrity (`verification-testing-and-appsec-pipeline`, `package-and-toolchain-ecosystem`)** — *Gaps 04, 05, 06, 12, 18, 21, 32, 33, 34, 35, 36, 38*
   - Label Browser IDE 32-trial checks `SAMPLED` (never `PROVED`) and distinguish `PROVED`, `REFUTED`, `SAMPLED`, `UNKNOWN`, and `UNMEASURED` across UI, JSON, CLI, and Playwright tests.
   - Fix `prpl mutate` to require a green baseline before mutating, forbid scoring 0 eligible mutants as `100%`, report killed/survived/invalid/timed-out/excluded separately, and propagate E2E `testing.run` child coverage and mutant kills.
   - Fix `prpl test` to reject invalid `--tier`, fail empty required tiers (`--ci --tier e2e`), report the actual executed engine (never claim both on `--vm`), expose configurable fuzz `--seed`/`--count`, fail `prpl doc` on 0 doc tests, and never dirty tracked snapshot files during workspace tests.
   - Fix `prpl build --frozen --offline` workspace root `prpl.lock` discovery from root, member, and unrelated CWD.
   - Fix `prpl init` starter scaffold (`[[package.authors]]`, zero duplicate `E054` `greet`, real production coverage > 0).
   - Make `prpl publish` atomic and immutable (temp staging so failed `--require-signature` leaves zero artifacts; reject same-version overwrite with changed payload; exclude local binaries and `.gitignore`).
   - Make `prpl spell --fix` collision-safe (reject renames that shadow existing bindings atomically), share `[spell]` config between CLI and `prpl-lsp`, fail non-zero on missing paths, and calibrate the technical dictionary so shipped `examples/` and `docs/` pass `prpl spell --check`.
   - Fix native runtime fault line reporting (`F002`/`F003`/`F005` never reporting `line 0`), separate missing-file diagnostics from `E001` syntax errors, fix context-sensitive `E030` hints, reconcile CLI `config`/`diag` commands, freeze all WASM fixtures (fixing 4 silently skipped inputs), eliminate release vs debug `prpl doc --readme --check` drift, and regenerate fresh single-candidate SLSA provenance matching every archive including `wasm-bundle.tar.gz`.

5. **Portal Mobile UX, Accessibility, Broken Chapter 5 & Flagship Tutorial Journey (`portal-ide-and-accessibility`, `alpha-production-readiness`)** — *Gaps 07, 13, 19 + 7 scenario-less requirements `R18`–`R24`*
   - Fix `docs/books_doc_test.prpl` Chapter 5 `@e2e` tier and fixture preservation in HTML + Browser IDE, and verify ALL 11 chapter "Open in IDE" links in Playwright.
   - Eliminate mobile horizontal overflow across all 45 portal pages at 320 px and 390 px, collapse mobile navigation so `<h1>` is above the fold (not at ~2,100 px), enforce a single `<h1>` per page (fixing 12 `<h1>`s on `ide/index.html` and `language/book.html`), add a skip-to-content link (reducing Tab count from 53 to ≤ 3), and make the Browser IDE usable at 390 px.
   - Deliver the 9-step evolving flagship settlement report tutorial journey (`acceptance-suite.md`) and add named `Scenario:` headings for `R18`–`R24` in `alpha-production-readiness`.

### Track B — Core Beta Feature Pillars & Qualification (Gaps 09, 15, 16, 17, 18, 22, 28, 37)

6. **Real `std/http` Client & Native TLS (`http-and-tls`)** — *Gap 09*
   - Replace synthetic `200 ok` stubs with live outbound HTTP/1.1 + TLS 1.2/1.3 (`rustls` in VM, opt-in **mbedTLS 3.x** in C11) and optional TLS termination in `http.serve_tls`, keeping `@unit` mock isolation (`E043`/`F007`), reconciling taint diagnostic code to `E016` (preserving `E040` for coverage), and unifying TLS configuration fields.
7. **Real `std/db` Drivers (`sql-database-drivers`)** — *Gap 09*
   - Replace synthetic `[{ id: 1 }]` stubs with real embedded SQLite (`rusqlite` bundled + conditional C11 `sqlite3.c`) and mandatory live PostgreSQL v3 extended-query wire protocol, reconciling taint code to `E016`, pinning typed row/null/blob/transaction semantics, and enforcing `[capabilities] db = true`.
8. **Multi-OS/Arch Prebuilt Releases, macOS Cross-Build & Compiler Performance (`multi-platform-releases`, `backend-facade-and-targets`)** — *Gaps 15, 22, 28, 32*
   - Fix macOS AArch64 cross-build (`strncasecmp`, decouple HTTP runtime from pure binaries, atomic output, explicit `macos-aarch64` ↔ `macos-arm64` mapping), ship and verify `prpl` + `prpl-grep` + `prpl-jq` across `linux-x86_64`, `linux-aarch64`, `macos-arm64`, and `windows-x86_64` with `install.sh` / `install.ps1` rollback safety, and eliminate the 90× incremental build cliff (`7.8 ms → 706 ms`) plus hot-loop / regex / query performance gaps.
9. **Hardware-in-the-Loop MCU & GPU Validation (`hardware-hil-validation`)** — *Gap 16*
   - Map all 7 declared MCU presets (`esp32c3`, `esp32c6`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`, `ch32v307`) to real board examples, linker scripts, and `hil_mcu_verify.sh` physical runs; execute `@gpu` kernels on real hardware drivers (`wgpu`/CUDA) with reconciled exact-int + `<= 1e-6` float parity and explicit fallback reporting.
10. **True-State VM & Native C11 DWARF Debugging + Signed `sndv.xyz` Package Index (`native-dap-and-registry`)** — *Gaps 15, 37*
    - Fix VM `prpl dap` pre-execution bug (`dap.rs#L166` showing future line values at line 2), add `-g` `#line` DWARF native debugging via `gdb --interpreter=mi3` / `lldb-dap`, and ship the signed static `https://prpl.sndv.xyz/registry/` index with key rotation and tamper rejection.
11. **External Validation Studies & 65-Case Acceptance Gate (`external-validation-studies`, `beta-acceptance-and-benchmark-protocol`)** — *Gaps 14, 17, 18*
    - Execute real pinned 1B-model constrained-decoding runs (`Qwen2.5-1.5B-Instruct` & `Llama-3.2-1B-Instruct`, `>= 80%` first-attempt on `check` + `test` + unseen inputs, `B-PER-2`), complete the 5-learner usability study after Chapter 5 repair (`B-PER-1`), and gate `v1.0.0-beta.1` on the complete 65-case acceptance suite (`B01a`–`B23a`) with zero failed or missing mandatory rows.

## Capabilities

### New Capabilities
- `data-ingestion-and-cli-tools`: Strict RFC 8259 JSON decoding (escapes, surrogates, trailing data, missing required fields), chunk-safe >256 KiB streaming, strict `prpl-jq` error exits, and artifact-bound honest benchmarks.
- `portal-ide-and-accessibility`: Chapter 5 + all-11-chapter Browser IDE verification, WCAG 2.2 mobile responsiveness (320/390 px, skip link, single `<h1>`), and the 9-step evolving settlement tutorial journey.
- `beta-acceptance-and-benchmark-protocol`: Executable 65-case acceptance suite (`B01a`–`B23a`), 295+ surface inventory reconciliation, single-candidate receipts, and 10-pair host-noise performance regression policy.
- `http-and-tls`: Real outbound HTTP/1.1 + HTTPS/TLS client and TLS-capable `http.serve_tls` across VM and C11 with `E016` taint tracking, `E043` unit-test mock isolation, and zero synthetic stubs.
- `sql-database-drivers`: Live embedded SQLite and mandatory live PostgreSQL v3 drivers for `std/db` with `E016` taint gating, `[capabilities] db = true`, transactions, and VM/C11 parity.
- `multi-platform-releases`: Reproducible prebuilt release packaging (`prpl`, `prpl-grep`, `prpl-jq`), atomic cross-builds, fresh single-candidate SLSA provenance, and rollback-safe `install.sh` / `install.ps1` across Linux x64/ARM64, macOS ARM64, and Windows x64.
- `hardware-hil-validation`: Automated flashing, UART/RTT telemetry for all 7 MCU presets, and live GPU compute execution against CPU oracle with reconciled precision rules.
- `native-dap-and-registry`: True suspended-state VM + `#line` DWARF native debugging in `prpl dap` plus a signed static/git-backed `sndv.xyz` package index with key rotation.
- `external-validation-studies`: Real pinned 1B-model constrained-decoding benchmark (`B-PER-2`) and 5-learner usability study (`B-PER-1`) with published reproducible reports.

### Modified Capabilities
- `compiler-frontend-and-pir`: Mutable type/unit checking, named/indirect 64-bit refinement enforcement, native C11 unit arithmetic, pre-bundle private visibility enforcement, Unicode parity, 223-entry stdlib/builtin parity, 24-module catalog unity, and 167/167 conformance reconciliation.
- `memory-and-execution-runtime`: Memory contract (`E045`/`E049`) enforcement across all commands + real `prpl profile` instrumentation, slab reload pre-reservation, bounded tree page reuse, pre-alloc `mem.limit`, general `cap N` concurrency, OTLP camelCase tracing, and non-silent distributed/file failures.
- `verification-testing-and-appsec-pipeline`: Honest `SAMPLED` vs `PROVED` labels, green-baseline & child-propagating `prpl mutate`, strict `prpl test` tier/engine/fuzz flags, frozen WASM/test inventories, and single-candidate release-binary verification stages.
- `package-and-toolchain-ecosystem`: Workspace root `prpl.lock` discovery, clean `prpl init` scaffold, atomic immutable `prpl publish`, collision-safe `prpl spell --fix` + shared CLI/LSP `[spell]` config, accurate native fault line numbers & diagnostics, plus `std/http`/`std/db` and `sndv.xyz` registry support.
- `backend-facade-and-targets`: Fixed `macos-aarch64` cross-build, decoupled pure-CLI linking (zero HTTP/TLS/SQLite bloat), `#line` DWARF emission, and per-unit incremental compilation + hot-loop/regex/query performance closure.
- `alpha-production-readiness`: Add explicit `Scenario:` blocks for requirements `R18`–`R24` so 100% of all 72 requirement headings carry executable acceptance scenarios.

## Impact

- **Crates affected:** `prpl-ast`, `prpl-parser`, `prpl-check`, `prpl-pir`, `prpl-stdlib`, `prpl-vm`, `prpl-backend-c11`, `prpl-backend-llvm`, `prpl-backend-gpu`, `prpl-wasm-web`, `prpl-test`, `prpl-spell`, `prpl-lsp`, `prpl-pkg`, `prpl-cli`, `prpl-config`, `prpl-fmt`.
- **Runtime C11 files affected:** `runtime/c11/prpl_slab.c`, `runtime/c11/prpl_tree.c`, `crates/prpl-backend-c11/c_src/{rt_core.c,rt_ops.c,rt_builtins.c,rt_collections.c,std_data.c,std_system.c}`.
- **Examples, Docs, Site & Benchmarks:** `examples/prpl_jq/`, `examples/prpl_grep/`, `examples/21_payments_workspace/`, `examples/https_client_server/`, `examples/sqlite_notes_api/`, `examples/embedded_mcu/`, `examples/settlement_journey/`, `docs/books_doc_test.prpl`, `scripts/build_pages.py`, `scripts/verify_*.sh`, `scripts/package_release.sh`, `benchmarks/`.
- **Evidence & Release:** Independent review evidence preserved under `openspec/changes/deliver-prpl-beta/review/`; `v1.0.0-beta.1` gated on 0 failed/missing mandatory rows across `B01a`–`B23a`, published to `https://prpl.sndv.xyz/` with MIT/permissive `cargo deny` compliance.

## Alpha.9 / Beta By-Design Architecture Multipliers (Scheduled from Alpha.8.7 `16.2`)

- **Perceus 32-bit Saturating RC + In-Place `Reuse` Tokens (`crates/prpl-opt/src/reuse.rs`):** Replace `shared: bool` sticky flags on `prpl_vlist_t` and `prpl_vrec_t` with 32-bit saturating reference counts and compile-time `drop`/`reuse` token insertion so unique records and lists recycle memory in-place without arena growth.
- **Struct-of-Scalars `UTy::Record(RecordId)`:** Lower flat numeric records (`Post`, `Vec3`, `Row`) to unboxed C11 structs in `emit_val/unboxed/`, eliminating 24-byte `prpl_val_t` boxing across record-heavy loops.
- **Unified 32B-Aligned `prpl_vec_view_t`:** Unify `prpl_uvec_i64_t`, `prpl_uvec_f64_t`, and packed narrow views behind a single cache-line-aligned descriptor for zero-copy AVX2/AVX-512/NEON kernels.
- **Worklist E-Graph with `(Interval, KnownBits, NonZero)` Analysis (`crates/prpl-opt/src/egraph.rs`):** Extend `prpl-opt`'s E-Graph to track abstract value intervals, known bits, and non-zero facts to prove bounds-check and overflow-check elimination directly in PIR.
- **Type-Level `Secret<T>` + PIR Capability/Taint Enforcement:** Constant-time `cmov` operations, mandatory `explicit_bzero` on scope exit, and PIR-level taint/capability verification preventing secret leakage across logs, JSON, or network boundaries.
