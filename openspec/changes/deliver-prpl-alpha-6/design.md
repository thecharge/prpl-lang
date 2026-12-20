## Context

PRPL `v1.0.0-alpha.5` ships a compiled zero-GC language with scoped arenas, `@get`/`@post` route decorators, dynamic cgroup-aware concurrency, a 100K DBpedia vector DB beating Qdrant 1.16.0 on parallel RPS (+20%) and Peak RSS (-40%), and an 11-stage release gate.
To make **`v1.0.0-alpha.6`** a practical, trustworthy, daily-driver production release, nine architectural upgrades must land cleanly without compromising zero-GC guarantees or blowing up release times.

## Goals / Non-Goals

**Goals:**
1. **Rich, unified, self-explaining type system:** Unify `Ty` and `SoundTy`; ship true fixed-width/unsigned integers (`i8`–`u64`, `usize`), `f32`/`f64`, fixed-point `Decimal`, full temporal types (`std/time`), first-class `bytes`/`char`/`TextBuilder`, wired `std/map`/`set`/`buf`/`once`/`pool`, domain primitives (`Uuid`, `Url`, `IpAddr`, `Json`), SI physical units, and high-fidelity LSP hover & diagnostics.
2. **Unified auto-doc generation + 0-click front-door UX:** Generate syntax/type/stdlib docs and LSP hover from one tested source of truth (zero `test "..." { ... }` wrapper leakage), put 3 boilerplate-free visually annotated runnable showcase scripts right on `site/index.html`, declutter `site/docs.html`, and add a 1-screen cheat sheet to `docs/PRPL-Syntax.md`.
3. **Genuinely usable GPU & embedded/MCU targets + compiler leftovers:** Real hardware-tested `@gpu` (SPIR-V/WGSL/PTX), zero-libc freestanding builds for all 7 MCU presets, elimination of the 90× incremental build cliff, VM DAP fix + native DWARF `-g`, and whole-program reachability tree-shaking with pure-CLI decoupling.
4. **Hybrid regex engine & full memory subsystem recheck:** Replace uncached Thompson-NFA-only regex with SIMD prefilter + lazy DFA + linear-time NFA fallback; audit and harden every memory engine (`Tree`/`Slab`/`Fixed-Slab`/`Ring`/`Board`), `mem.limit` pre-alloc charging, `pkg.toml`/`cluster.toml` contracts, real `prpl profile`, and WASM arena reuse.
5. **2×–10× HTTP router, cross-platform async & native DB sockets:** Compile-time perfect-hash / flat compressed radix trie `http.Router` + vectored I/O, `epoll`/`kqueue`/`IOCP` async reactor, native `std/net` TCP/UDP/Unix sockets with TLS 1.3, and real native-socket PostgreSQL v3 + Redis RESP + embedded SQLite drivers in `std/db`.
6. **Unified examples & gauntlet surface + three production monorepo head-to-head benchmarks (including PRPL→Python bindings):** Unify all examples and gauntlet suites under one codebase/runner/site surface, close Vector DB 100K/1M Qdrant upload+index & recall gaps, and ship three full PRPL monorepos:
   - **#1:** `examples/observability_otlp` (OTLP + PromQL + REST, 64 MB cgroup RAM) vs **Prometheus** & **VictoriaMetrics** (TSBS + `telemetrygen`).
   - **#2:** `examples/durable_orchestrator` (Durable Execution & AI Agent Orchestrator backed by PostgreSQL via native `std/db` sockets, 64 MB cgroup RAM) vs **Temporal**.
   - **#3:** `examples/bpe_tokenizer` (Hugging Face / `tiktoken`-compatible BPE Tokenizer + PRPL C ABI shared-library export + native **Python bindings**) vs **Hugging Face `tokenizers`** & **`tiktoken`**.
7. **< 20 min durable release pipeline with 100% full-codebase proof:** Content-addressed incremental receipts across every verification stage (including unnarrowed workspace mutation testing, dynamic full-workspace coverage, full-surface spell check, and full-boundary STRIDE security).

**Non-Goals:**
- General-purpose garbage collection or reference-counting fallback (scoped arenas, `Ring`, and `Board` remain the sole memory model).
- Synthesized/toy benchmark payloads for the OTLP/PromQL observability engine (must run standard TSBS and OpenTelemetry `telemetrygen` workloads over 1:1 interoperable APIs).
- External cloud CI dependencies (the entire release and caching architecture remains 100% local-first and reproducible).

## Decisions

### 1. Single Canonical Type Representation (`TypeTable` / `TypeId`)
- **Choice:** Promote `SoundTy` (interned via `TypeTable` / `TypeId`) as the single canonical type representation shared by `prpl-check`, `prpl-pir`, `prpl-vm`, `prpl-backend-c11`, `prpl-backend-llvm`, `prpl-backend-gpu`, `prpl-backend-wasm-lite`, `prpl-diag`, and `prpl-lsp`. Remove the lossy 10-variant `prpl_check::Ty` shadow enum.
- **Rationale:** Guarantees every compiler pass, backend, diagnostic, and LSP hover sees exact widths, signs, bounds, shapes, units, and record fields.

### 2. Fixed-Width & Wide Numerics (`i8`–`i256`, `u8`–`u256`, `f16`–`f128`), `Decimal`, ISO Domain Types & `std/time`
- **Choice:** Distinct signed/unsigned integers up to 256-bit (`i8..i256`, `u8..u256`, `usize`) and IEEE-754 floats (`f16`, `bf16`, `f32`, `f64`, `f128`) as zero-allocation stack/arena value types (using `__int128` / 4×`uint64_t` limb arithmetic for 256-bit and `_Float128`/soft-IEEE128 fallback for `f128`), with checked default arithmetic + explicit `.wrapping_*()`/`.saturating_*()` and `as` conversions; 128-bit `Decimal` (`{ mantissa: i128, scale: u8 }`); clock-domain-separated `std/time` (`Instant`, `Duration`, `Timestamp`, `Date`, `Time`, `DateTime`) with zero-allocation RFC 3339 / ISO 8601 arena formatting; and a researched built-in suite of ISO & standard domain types (`Email`, `E164`, `PostalAddress`, `CountryCode`, `LanguageTag`, `Currency`, `Money`, `Iban`, `Bic`, `Uuid`, `Ulid`, `Url`, `IpAddr`, `Cidr`, `MacAddr`, `Hostname`, `SemVer`, `MimeType`, `Json`).
- **Rationale:** Covers crypto/ledger/UUID/ML/scientific/financial workloads natively in PRPL without heap churn, and eliminates repetitive boilerplate validation of everyday ISO standards while preserving full custom user `type` extensibility.

### 3. Single-Source-of-Truth Auto-Doc Generation & 0-Click Showcase UX
- **Choice:** Drive `PRPL-Syntax.md`, `stdlib-reference.md`, `site/index.html`, `site/docs.html`, and `prpl-lsp` hover from one shared `TypeDoc` + `catalog.rs` + clean runnable snippet manifest. Strip test harnesses automatically during doc extraction so examples are verified by `prpl test` without rendering `test "..." { ... }` boilerplate to readers.
- **Rationale:** Eliminates doc drift, fixes the `kb.json` substring hover bug, and cuts visitor time-to-syntax from 3–4 clicks to **0 clicks**.

### 4. Real GPU (`wgpu`/Vulkan/CUDA) & MCU Silicon + External Board Definition TOMLs
- **Choice:** Split `prpl-backend-gpu` into validated kernel IR → SPIR-V/WGSL/PTX emission with a real host dispatch runtime (`wgpu` / CUDA driver) verified against CPU oracle (`exact int`, `<= 1e-6 float`) and explicit diagnostic fallback. Separate **built-in MCU silicon support** (`esp32c3`, `esp32c6`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`, `ch32v307` with strictly freestanding `prpl_rt_freestanding` — zero POSIX, zero `malloc`, zero `pthread`, static `FixedSlab`) from **selectable external Board Definition TOMLs** (`boards/*.toml` or `board.toml`, selected via `pkg.toml` or `--board`). The compiler and `prpl-lsp` load the selected board TOML to synthesize an intuitive, typed `board.*` port/pin namespace (`board.led`, `board.uart0`, `board.i2c0`, `board.spi0`, `board.pwm0`, `board.adc0`) with autocomplete, hover pinout docs, and compile-time pin-conflict checks.
- **Rationale:** Keeps board hardware definitions cleanly decoupled from the language core while giving embedded developers intuitive, LSP-checked port handling instead of arcane register constants.

### 5. Researched Hybrid Regex Engine (SIMD Prefilter + Lazy DFA + Linear-Time NFA)
- **Choice:** Run a documented research & comparative benchmark pass (evaluating RE2 / Rust `regex` hybrid SIMD prefilter + lazy DFA + PikeVM, Hyperscan/Vectorscan multi-pattern SIMD, and PCRE2 JIT tradeoffs) before implementing a 3-tier engine: (1) compile-time literal/prefix extraction with SIMD `memchr`/Teddy prefiltering, (2) bounded-cache lazy DFA for the common linear scan path, and (3) PikeVM/Thompson-NFA fallback for captures and complex alternations—guaranteeing `O(n)` worst-case linear time (zero ReDoS), precompiled `Regex` handles, and capability-free pure in-memory matching.
- **Rationale:** Grounds the regex redesign in empirical evidence while closing the `prpl-grep` regex throughput gap against `ripgrep` and preserving linear-time security guarantees.

### 6. Full Memory Subsystem Recheck & Hardening
- **Choice:** Conduct a dedicated audit and hardening pass across `Tree`, `Slab`, `Fixed-Slab`, `Ring`, `Board`, and scoped arenas: wire `pkg.toml`/`cluster.toml` memory & spill contracts (`E045`, `E049`) into every CLI entry point, charge `mem.limit` *before* host allocation, fix slab eviction before reload, bound retained tree pages, instrument real owner counters in `prpl profile`, implement WASM linear-memory freelist reuse on rewind, and gate on ASan/LSan/UBSan/TSan.
- **Rationale:** Deterministic memory is PRPL's core promise; every allocator contract must be real, observed, and enforced.

### 7. 2×–10× HTTP Router Redesign, Cross-Platform Async & Native DB Sockets
- **Choice:** Compile `@get`/`@post`/`@validate` routes into a flat, cache-line-aligned compressed radix trie (with perfect-hash dispatch for static routes) using SWAR/SIMD method+path scanning, zero-`MSG_PEEK` `SO_REUSEPORT` ring-buffered socket reads, `writev` scatter-gather responses, and zero-copy arena slices for headers/params. Expose non-blocking `std/net` TCP/UDP/Unix sockets over `epoll` (Linux, plus optional `io_uring`), `kqueue` (macOS/BSD), and `IOCP` (Windows), and build native-socket **PostgreSQL v3** (extended query, SCRAM-SHA-256, TLS, pooling), **Redis RESP2/RESP3**, and **embedded SQLite** drivers on top of it.
- **Rationale:** Eliminates per-request allocations and pointer chasing in HTTP routing (2×–10× speedup) and replaces synthetic DB stubs with real production database connectivity.

### 8. Unified Examples & Gauntlet Architecture + Two 64 MB Production Monorepo Benchmarks
- **Choice:** Standardize every example and gauntlet suite under a single `benchmarks/gauntlet/` contract (unified manifest, cgroup container pinning, cold + hot + chaos + DR/restore runner, verifier, and Performance Lab JSON schema).
  - **#1 (`examples/observability_otlp`):** Production PRPL monorepo with `pkg.toml`/`cluster.toml`/`config.json`, Repository/Strategy/Pipeline/Ring-Board-MVCC patterns, bounded `FixedSlab` time-series chunks (gorilla/delta-of-delta + bitpacked blocks), DR snapshot/WAL backup & restore, exposing 1:1 **OTLP/HTTP** (metrics, logs, traces), **Prometheus Remote Write**, **PromQL HTTP API**, and a **REST control plane**—benchmarked cold & hot via **TSBS** and **OpenTelemetry `telemetrygen`** against **Prometheus** and **VictoriaMetrics** in identical **64 MB RAM cgroup-pinned containers**.
  - **#2 (`examples/durable_orchestrator`):** Production PRPL monorepo backed by **PostgreSQL** via PRPL's native `std/db` PostgreSQL v3 socket driver (`[capabilities] db = true`, pooled transactions, `E016` taint safety), with `pkg.toml`/`cluster.toml`/`config.json`, Event-Sourcing / State-Machine / Saga-Compensation / Circuit-Breaker / Strategy / Repository patterns, deterministic history replay, timers, signals, retries, idempotency keys, AI agent tool-call checkpoints, mid-flight `SIGKILL` & rollback drills, and DR backup/restore—benchmarked cold & hot head-to-head against **Temporal** in identical **64 MB RAM cgroup-pinned containers**.
  - **#3 (`examples/bpe_tokenizer` + PRPL C ABI & Python Bindings):** Production PRPL monorepo implementing byte-level BPE training, hybrid-regex pre-tokenization, merge-rank encoding, exact UTF-8 decoding, and `cap` parallel batch encoding with Hugging Face `tokenizer.json` / `tiktoken` compatibility. Compiled via `prpl build --shared` into a clean C ABI `.so`/`.dylib`/`.dll` + generated C header and wrapped in idiomatic Python bindings (`encode`, `decode`, `encode_batch`, `train`) benchmarked head-to-head against **Hugging Face `tokenizers`** and **`tiktoken`**.
- **Rationale:** Proves PRPL's bounded-RAM, zero-GC, native-DB-socket, and cross-language FFI embedding strengths on real, industry-standard production workloads.

### 9. Universal Content-Addressed Stage Receipts & Selective Test/Bench Controls (`< 20 min` Pipeline)
- **Choice:** Every verification stage emits a signed Merkle-keyed receipt `(unit_sources, transitive_deps, toolchain, policy)` in `target/qualification/receipts/<stage>/`. Untouched units carry forward in `O(1)`; added/modified units and reverse dependents execute fresh; removed units are pruned; full-workspace Rust/Mull/Stryker mutation testing and dynamic full-workspace coverage/spell/STRIDE gates seal into one release manifest proving `100%` of `HEAD` in `< 20 min`. Additionally, `./release.sh` exposes explicit, auditable flags `--exclude-tests <suite1,suite2>` and `--bench=none|all|<suite1,suite2>` (recorded transparently in the release manifest, never silent) so heavy benchmarks or specific suites can be selectively run, added, or skipped on demand.
- **Rationale:** Makes full-codebase assurance durable, fast, and ergonomically controllable without ever silently hiding skipped checks.

## Risks / Trade-offs

- **[Risk] Large scope across 9 workstreams in alpha.6** → **Mitigation:** Sequence Phase 1 (incremental `< 20 min` pipeline + tree-shaking) first so every subsequent workstream lands with fast, durable, full-codebase verification; land each vertical slice behind its own acceptance gate.
- **[Risk] 64 MB cgroup cap on OTLP/PromQL under heavy TSBS + `telemetrygen` load could trigger OOM if series cardinality is unbounded** → **Mitigation:** Enforce bounded `FixedSlab` active-head pools + deterministic block compaction/spill-to-disk ring buffers inside the 64 MB cgroup budget, with explicit backpressure metrics rather than unbounded heap growth.
- **[Risk] GPU & MCU hardware availability on every dev machine** → **Mitigation:** Run deterministic software-adapter (`wgpu` lavapipe/llvmpipe) + QEMU MCU emulation in the standard local gate, plus hardware-in-the-loop (`hil_mcu_verify.sh` / real GPU driver) receipts when hardware is attached, with explicit provenance tagging (never silent stubbing).
- **[Risk] Over-caching could mask transitive changes** → **Mitigation:** Include transitive dependency graphs, compiler binary SHA-256, and policy hashes in every receipt key, plus negative-control tests and a `--no-cache` verification mode.

## Open Questions

1. **Timezone database distribution for `std/time`:** Proposed default: UTC + fixed offsets in core/WASM/MCU, host OS `tzdata` on Linux/macOS/Windows. Confirm if embedded TZDB is needed for WASM/containers.
2. **Unsigned/typed literal suffixes:** Proposed default: both contextual inference (`let x: u8 = 255`) and optional suffixes (`42u64`, `255u8`, `19.99dec`).
