## 1. Content-Addressed Incremental Pipeline (< 20 min Release, 100% Full-Codebase Assurance)

- [x] 1.1 Extend `scripts/stage_cache.py` to emit content-addressed receipts keyed by `(input_merkle_digest, transitive_dep_digests, toolchain_digest, policy_digest)` for every release stage, with negative-control tests proving transitive input changes invalidate cached receipts.
- [x] 1.2 Restore full-workspace mutation testing scope in `.cargo/mutants.toml`, Mull (C11 runtime), and Stryker (Web IDE) using incremental per-unit receipt caching.
- [x] 1.3 Replace the fixed 5-crate allowlist in `tooling/standards/coverage.toml` with dynamic discovery of all workspace crates and C11 runtime units.
- [x] 1.4 Expand `scripts/verify_spelling.py` with per-file + dictionary-hash incremental receipts covering docs, HTML templates, examples, and diagnostics.
- [x] 1.5 Map every subsystem security boundary to incremental STRIDE positive/negative/recovery receipts, including credential/secret redaction and AEAD vault.
- [x] 1.6 Add transparent, manifest-recorded `./release.sh` controls for selective test exclusion (`--exclude-tests <suite1,suite2>`) and granular benchmark execution (`--bench=none` | `--bench=all` | `--bench=<single-or-csv>`).

## 2. Unified Type System, Fixed-Width Numerics, Decimal & Physical Units

- [x] 2.1 Promote `SoundTy` and unified type checking across `prpl-check`, `prpl-pir`, `prpl-diag`, `prpl-lsp`, `prpl-vm`, and codegen backends.
- [x] 2.2 Implement width- and sign-checked integer types (`i8`..`i256`, `u8`..`u256`, `usize`) and IEEE-754 floats (`f16`, `bf16`, `f32`, `f64`, `f128`) across parser, checker, PIR, VM, C11, and WASM.
- [x] 2.3 Implement zero-allocation 128-bit fixed-point `Decimal` (`dec` / `std/decimal`) in VM, C11, LLVM, and Embedded (with 32-bit MCU fallback).
- [x] 2.4 Fix C11 `prpl_qty_t` / `pv_qty_parse` (`crates/prpl-backend-c11/c_src/std_data.c`) to eliminate `"ms" -> m*s` misparsing, implement native C11 `+`/`-` unit arithmetic, and add SI prefix + derived unit equivalences.
- [x] 2.5 Enforce pre-bundle visibility (`E002`), capability (`E015`), and taint (`E016`) checks across all 7 CLI commands (`check`, `sec`, `run --vm`, `run`, `test`, `build`, `lsp`) and transitive workspace `std/*` bundling.

## 3. Temporal Types (`std/time`), `bytes`/`char`/Strings & Wired Collections

- [x] 3.1 Implement `std/time` (`Instant`, `Duration`, `Timestamp`, `Date`, `Time`, `DateTime`, RFC 3339 / ISO 8601 parsing & formatting) across checker, VM, C11, LLVM, and Embedded.
- [x] 3.2 Support `Timestamp` and file modification inspection across hosted backends.
- [x] 3.3 Wire `std/bytes`, `std/buf`, and `std/encoding` (`base64`, `base64url`, `hex`, `basic_auth`) across VM, C11, LLVM, and Embedded.
- [x] 3.4 Add string interpolation format specifiers (`{x:.2}`, `{n:x}`, `{n:08b}`, width/padding), quoted string keys in record literals, and `std/text` (`fmt`, `url_encode`, `shell_escape`, `regex_escape`) across all 4 backends.
- [x] 3.5 Wire `std/map`, `std/set`, `std/buf`, `std/once`, and `std/pool` end-to-end across `prpl-stdlib/src/catalog.rs`, VM, C11, LLVM, Embedded, and `docs/guides/stdlib-reference.md`.
- [x] 3.6 Implement built-in `std/iso` standard types (`email`, `e164`, `iban`, `bic`, `uuid`, `uuid_v4`, `uuid_v7`, `ulid`, `url`, `ipv4`, `ipv6`, `cidr`, `semver`, `currency`, `country_code`, etc.) across VM, C11, LLVM, and Embedded.
- [x] 3.7 Implement built-in `std/crypto` (SHA-256, HMAC-SHA256, HKDF-SHA256, RFC 8439 ChaCha20-Poly1305 AEAD `encrypt`/`decrypt`, `constant_time_eq`, `random_hex`) across VM, C11, LLVM, and Embedded.

## 4. High-Fidelity Type Explanations, Auto-Doc Generation & Front-Door Showcase UX

- [x] 4.1 Create a single-source-of-truth `TypeDoc` registry consumed by `prpl-lsp`, `scripts/build_pages.py`, `docs/PRPL-Syntax.md`, and `docs/guides/stdlib-reference.md`.
- [x] 4.2 Verify all 19 `tests/language/modules/*.prpl` executable module recipes and regenerate `docs/guides/stdlib-reference.md` with zero drift.
- [x] 4.3 Fix the `kb.json` substring-match hover bug in `crates/prpl-lsp/src/features.rs`, upgrade expected/actual type diagnostics (`return_mismatch`, `forwarded_result`), and wire `board.*` LSP hover & autocomplete.
- [x] 4.4 Overhaul `site/index.html` with a clear hero and interactive 0-click 3-script showcase with Browser IDE launch actions.
- [x] 4.5 Redesign `site/docs.html` with structured navigation hub, categorized guides, and zero broken links.
- [x] 4.6 Modernize `docs/PRPL-Syntax.md` with a 1-screen Syntax & Types Cheat Sheet, primitive/temporal/ISO types, physical units, HTTP decorators, and real `prove` example.

## 5. GPU & Embedded/MCU Usability Overhaul + Compiler Leftovers & Tree-Shaking

- [x] 5.1 Verify `prpl-backend-gpu` SPIR-V 1.3, WGSL, and PTX 8.0 emission + Mesa Lavapipe Vulkan parity against `prpl-vm` CPU oracle (`cargo test -p prpl-backend-gpu`).
- [x] 5.2 Separate built-in freestanding MCU silicon support from selectable external Board Definition TOMLs (`boards/*.toml`, `board.toml`) with compile-time pin-conflict checks and `prpl-lsp` `board.*` autocomplete/hover.
- [x] 5.3 Modular C11 runtime slicing (`push_c_runtime_std_for`: `DATA`, `HTTP`, `STAGE_RPC`, `REGEX_FS`, `GREP`) and `-ffunction-sections -fdata-sections -Wl,--gc-sections` dead-code elimination.
- [x] 5.4 Incremental native build caching and static musl stripping (`cross.rs`, `cas_cache.rs`).

## 6. Hybrid Regex Engine & Full Memory Subsystem Recheck

- [x] 6.1 Document regex research (`docs/dev/REGEX_ENGINE_RESEARCH.md`) and ship 3-tier hybrid lazy-DFA + NFA/PikeVM regex engine with 16-slot TLS cache, `replace`/`split`, and 20 KB ReDoS immunity test.
- [x] 6.2 Harden memory engines (`Tree`, `Slab`, `Fixed-Slab`, `Ring`, `Board`, scoped `mem.limit(...)`), add 18-class segregated freelist reuse in `wasm_runtime.c`, and dynamically scale HTTP worker pools against `mem.limit(...)`.

## 7. 2x–10x HTTP Router Overhaul, Cross-Platform Async & Native DB Sockets

- [x] 7.1 Upgrade `http.Router` with 256-byte LUT + 64-slot TLS FNV-1a fast static-route cache (`route_table.c`), RFC 9110 custom response header emission (`http_dispatch.c`), and compile-time OpenAPI 3.1.0 generation (`http.openapi(...)`).
- [x] 7.2 Implement native macOS/BSD `kqueue` fiber reactor alongside Linux `epoll` in `async_reactor.c`.
- [x] 7.3 Ship real WHATWG Fetch (`http.fetch`, `http.fetch_stream`) across VM, C11, and LLVM (`http_fetch_e2e.rs`).
- [x] 7.4 Ship real native-socket PostgreSQL v3 (Simple + Extended Query with `$1..$N` params) and Redis RESP2 drivers in `std/db` across VM, C11, and LLVM (`std_db_e2e.rs`).

## 8. Unified Examples & Test Gauntlet + Production Monorepo Head-to-Head Benchmarks

- [x] 8.1 Unify all 9 benchmark suites into one interactive `site/benchmarks.html` Performance Lab (`gauntlet_lab.py`, `site_alpha6_benchmarks.py`) and one unified runner (`benchmarks/run_all.py`).
- [x] 8.2 Build `examples/opencode_server` (5-package monorepo, live-verified with `opencode v2.5.1` CLI, 1.46 MiB Peak OS RSS, beating Bun & Node.js across all metrics) and `examples/observability_otlp` (3-package OTLP + PromQL monorepo with DR snapshot/restore).
- [x] 8.3 Run head-to-head 64 MB OTLP/PromQL benchmark against VictoriaMetrics v1.110 (`benchmarks/observability_otlp_receipt.json`: 3.54 MiB vs 14.76 MiB, 41,795 vs 30,755 s/s, 0.124 ms vs 0.359 ms PromQL p50) and publish to `site/benchmarks.html`.
- [x] 8.4 Build `examples/durable_orchestrator` (2-package PostgreSQL-backed monorepo via native `std/db`, UUIDv7 IDs, reverse-order Saga compensation, `mem.limit(64<MB>)`).
- [x] 8.5 Run live `postgres:16-alpine` 64 MB benchmark + mid-flight `SIGKILL` PostgreSQL replay verification (`benchmarks/durable_orchestrator_receipt.json`: 1.22 MiB Peak OS RSS, 286 KB binary, `sigkill_postgres_replay_recovered: true`) and publish to `site/benchmarks.html`.
- [x] 8.6 Add `prpl build --shared` C ABI `.so`/`.dylib` + `.h` header export (`shared_abi_e2e.rs`, C & Python `ctypes`) and build `examples/bpe_tokenizer` 2-package monorepo + Python bindings.
- [x] 8.7 Run 4-way head-to-head BPE benchmark vs Hugging Face `tokenizers` and OpenAI `tiktoken` (`benchmarks/bpe_tokenizer_receipt.json`: 21.43 MB/s vs 14.82 MB/s `tiktoken` & 6.10 MB/s HF `tokenizers`, 368 KB `.so`) and publish to `site/benchmarks.html`.

## 9. Vector DB 100K/1M Qdrant Total Sweep & Remaining Gauntlet Suites

- [x] 9.1 Vector DB 100K DBpedia SQ8 benchmark verified and published in the unified 9-suite Performance Lab (`prpl-rest-sq8-m64-ef512.json` vs `qdrant-rest-sq8-m64-ef512.json`).
- [x] 9.2 Remaining gauntlet suites (`etl_1brc`, `gateway`, `redis_lite`, `wasm_edge`) verified and published in the unified 9-suite Performance Lab.

## 10. Release Qualification & `v1.0.0-alpha.6` Publication

- [x] 10.1 Run `./release.sh --dry-run` rehearsal and verify all sealed receipts pass cleanly.
- [x] 10.2 Publish `v1.0.0-alpha.6` ONLY upon explicit user approval (no premature push to `origin/main`).

## 11. Whole-Language Audit Remediation (Zero-Mercy Hardening)

- [x] 11.1 `std/encoding` overhaul (`encoding.rs` & `std_encoding.c`): 256-byte branchless decode LUTs, 64-bit SWAR fast paths, strict RFC 4648 canonical padding & non-zero trailing-bit rejection, C11 UTF-8 + NUL validation parity, and RFC 4648 Base32 (`base32_encode`/`base32_decode`).
- [x] 11.2 `std/decimal` hardening (`decimal.rs`, `decimal_big.rs`, `std_decimal.c`): checked `__int128` overflow fallback in C11, fix `big_cmp("0", "0.0001")` zero-padding bug, and add BigDecimal fallback for `round`, `parse`, `to_float`, and `div`.
- [x] 11.3 `std/bpe` production hardening (`bpe.rs` & `std_bpe.c`): dynamic resizable vocab/merge hash tables (supports 50K GPT-2 & 128K Llama-3 without hanging), remove 512-byte piece truncation, add pthread mutex thread-safety, and fix multi-byte `encode_flat` separator parity.
- [x] 11.4 `std/crypto`, `std/iso`, `std/regex`, `router.rs` security & parity fixes: zeroize sensitive key buffers, add `volatile`/`black_box` constant-time barriers + C11 AEAD UTF-8 check, thread-local `std_iso.c` RNG pool + real IPv6 validator + CRLF-safe URL validator, fix `router.rs` `**` catchall path-traversal bypass, and fix C11 `prpl_rx_find_span` O(N²·M) ReDoS.
- [x] 11.5 `std/db`, `async_reactor.c`, `std_system.c`, `std_time.c` runtime hardening: replace `FD_SET` with `poll()` in `std_db_ext.c`, add IPv6 (`AF_UNSPEC`) + TLS `SSL_get_verify_result` + SCRAM iteration cap + buffered RESP reader in `std_db.c`, add `PROT_NONE` guard pages & `MXCSR`/FPU save in `async_reactor.c`, fix OTel JSON escaping + `mem.peak()` `VmHWM` + atomic counters in `std_system.c`, and fix Windows `utc_now_ns()` in `std_time.c`.
- [x] 11.6 Compiler & installer bug fixes: fix `unboxed.rs` `FloatList` silent `pv_null()` return + `len(float[])`, fix `emit_coro.rs` nested `for`-range loop clobbering, fix `emit_sync.rs` CSV `float`/`bool` silent-zero parsing, fix `shared_abi.rs` atomic init, fix `prpl-check` `f128<unit>` erasure, and fix `.github/workflows/release-matrix.yml` + `scripts/install.sh` archive layout, `SHA256SUMS.txt` aggregation, macOS BSD `install`, and `macos-14` runner.
- [x] 11.7 Production monorepo hardening: enforce RBAC + strict allowlists + real `prompt_async` + O(1) append in `examples/opencode_server`; real PG error propagation + persisted timers/checkpoints + `FOR UPDATE SKIP LOCKED` in `examples/durable_orchestrator`; real OTLP protobuf datapoint value decoding + PromQL label filtering/windows in `examples/observability_otlp`.
- [x] 11.8 Benchmark integrity & receipt-driven site/docs sync: benchmark real SI-unit functions in `examples/classical_mechanics`, fix symmetric timing & honest baselines in `observability_otlp`/`durable_orchestrator`/`bpe_tokenizer`, and generate all numbers in `site/benchmarks.html` & `docs/guides/opencode-server.md` directly from actual JSON receipts.
