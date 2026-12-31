## Context

PRPL `v1.0.0-alpha.8.8` shipped across all 5 native platforms (`linux-x86_64`, `linux-aarch64`, `macos-aarch64`, `macos-x86_64`, `windows-x86_64`) with a stateless `workflow_dispatch` GitHub worker pool and verified hotfixes for type-refinement invariants, HTTP smuggling, optimizer LICM soundness, and transitive task scanning. An independent post-hotfix verification audit confirmed those fixes while identifying four concrete remaining runtime/assurance boundaries:
1. **8-concurrent-writer HTTP/DB timeouts (~25% on both GCC/glibc and Zig/static-musl):** `http_pool.c:736,756` acquires global `pthread_rwlock_wrlock(&server->state)` across blocking DB I/O and forces `async_reactor.c:398` back to blocking `poll()`, collapsing effective write concurrency to 1, triggering non-FIFO rwlock barge-in starvation past `PRPL_HTTP_IDLE = 5s`, and allowing `prpl_epoll_sweep` to drop unread co-located sockets. Secondary causes in `std_db.c` include non-FIFO `pthread_cond_broadcast`, `CLOCK_REALTIME` deadlines, `10s > 5s` timeout inversion, `prpl_pg_conn_alive` `r > 0` dirty-socket false positives, and `listen(s, 64)`.
2. **Zig/static-musl TLS unavailability:** `cross.rs:387-417` builds static-PIE musl binaries where `dlopen("libssl.so.3")` always returns `NULL`, failing `net.tls_connect`/`db.*` TLS and degrading `http.serve_tls` to per-connection `openssl s_server -naccept 1`.
3. **Undeclared ambient environment ignored by `prpl-task` cache:** `runner.prpl` invokes `os.run('sh', ['-c', ...])` inheriting the ambient environment while `cache.prpl` hashes only declared `env:`/`dotenv:`.
4. **Synthetic release receipts & tag-to-provenance drift:** `release_pipeline.py` accepts 13 identical-SHA receipts without `status`/`exit_code` or cryptographic authentication, and `git tag -f` moved `v1.0.0-alpha.8.8` 8 commits ahead of the Linux/WASM provenance commit while CI unit tests ran only on `linux-x86_64`.

Alongside these P0/P1 remediations, `v1.0.0-alpha.8.9` consolidates our nine completed research tracks (Hypergraph Regression Prevention, 100x SQLite Schema v2, Bidirectional Hypergraph & Centered HyperVec, Cross-Attention Clusters & LSP Debt, Lemire SIMD/Bitset, Modular 5x–10x Compiler, MCP/IDE/Ecosystem/GPU/Embedded/Mobile/FPGA, Docs Excellence, and Compliance Due-Diligence).

## Goals / Non-Goals

**Goals:**
- **Zero-timeout fair concurrency:** Eliminate global rwlock serialization across external I/O in `http.serve`, enforce FIFO ticket fairness and `CLOCK_MONOTONIC` admission in `std_db.c`, and prove 0 timeouts at 8, 32, and 64 concurrent writers on both GCC/glibc and Zig/static-musl.
- **Fail-closed TLS capability boundary:** Detect TLS usage at compile time, fail closed on targets without a real TLS provider, support static-musl TLS linking + dynamic `*-linux-gnu` targets, and emit machine-readable target capability receipts.
- **Hermetic task caching & authenticated release provenance:** Sanitize ambient env (`env -i`) by default in `prpl-task`, authenticate every gate receipt (local HMAC / portable Ed25519) with mandatory `exit_code == 0` and `status == "passed"`, bind tags immutably to sealed candidate provenance, and verify all 5 platforms in CI.
- **Hypergraph-enforced regression prevention & 100x SQLite scaling:** Turn every `alpha.8.8` regression class into a `< 150 ms` fail-closed hypergraph gate backed by SQLite Schema v2, centered `HyperVec`, bidirectional search, Q16.16 GBDT mutant prioritization, and requirements-directed closure.
- **5x–10x compile speed, Lemire SIMD & `$0` ecosystem/hardware/docs parity:** Precompile `libprpl_rt_<engine>.a`, ship hardware bitset/Eisel-Lemire/FastRange/SIMD UTF-8 kernels, built-in `prpl mcp`, IDE extensions, `$0` GPU/embedded/mobile/FPGA verification, OCaml-style interactive Tour + Language Manual + `odoc`-grade 65/65 `std/*` (785/785 methods) API docs, 100% Language & Skills compliance (`agentskills.io` + `llmstxt.org` + full-domain 1B/3B evals), and formal/security/Windows parity.

**Non-Goals:**
- Bundling heavy external EDA/mobile/GPU toolchains (Yosys, Verilator, Vivado, Xcode, Android NDK, Renode) inside the `prpl` binary; all external toolchains remain pluggable and verified at the handoff boundary via typed receipts.
- Replacing real PostgreSQL testing with SQLite WAL mocks in production certification claims; all benchmarks must state exact backend topology and report successful RPS alongside errors/timeouts.
- Introducing paid CI runners or paid registries; all distribution, IDE, GPU, embedded, and mobile CI pipelines target the `$0` OSS tier.

## Decisions

1. **Stateless HTTP concurrency + FIFO writer tickets (vs. per-route fine-grained locks):**
   - Compile-time analysis (`emit_val/features.rs`) already knows whether an `http.serve` handler mutates in-process `board` state. Running stateless/external-DB handlers under `rdlock` unlocks full fiber-yielding concurrency immediately with zero API breakage, while a FIFO ticket queue in front of `wrlock` (for truly stateful writers) and `prpl_pg_pool_reserve` eliminates barge-in starvation on both glibc and musl.
2. **Compile-time TLS capability gate + static TLS option (vs. runtime CLI fallback):**
   - Silent degradation to `openssl s_server -naccept 1` or plaintext is a deployment hazard. Static `module_uses_tls` detection in `features.rs` paired with `TlsProvider` (`StaticOpenSsl`/`StaticMbedTls`/`DynamicOpenSsl`/`None`) and a machine-readable `.capabilities.json` receipt makes TLS support explicit and verifiable at build time.
3. **Default hermetic `env -i` in `prpl-task` (vs. hashing entire ambient environment):**
   - Hashing the entire ambient environment causes spurious cache misses from `PWD`/`OLDPWD`/`SHLVL`/`CI_*` noise, while ignoring it causes false cache hits (`AUDIT_SWITCH`). Running commands under `env -i` with a minimal safe baseline + declared `env:`/`dotenv:` is deterministic and portable; legacy tasks can opt out with `hermetic: false` at the cost of non-cacheable `unknown` evidence.
4. **Explicit `local` (HMAC) vs. `portable` (Ed25519) receipt authentication (vs. schema-only checks):**
   - Schema checks cannot distinguish synthetic fixtures from executed gates. Binding every receipt to out-of-tree HMAC (`local`) or pinned Ed25519 (`portable`) plus mandatory `exit_code == 0`, `status == "passed"`, `output_sha256`, and distinct per-gate `verifier_digest` closes synthetic receipt injection while keeping local workflows zero-friction.
5. **Immutable sealed-candidate tag + post-tag manifest commit (vs. force-retagging):**
   - Force-retagging after manifest updates creates provenance/tag drift. Keeping the release tag permanently bound to the exact binary candidate SHA (`SLSA gitCommit == tag commit`) and landing Homebrew/Scoop/WinGet/Snap SHA updates as a post-tag `main` commit preserves 1:1 binary-to-source provenance.
6. **Externalized `libprpl_rt_<engine>.a` + SQLite Schema v2 (vs. monolithic `include_str!` and string-keyed SQLite):**
   - Precompiling runtime archives eliminates `> 90%` of per-build C compilation work (`11s -> <= 500 ms`), and 64-bit OIDs + 16-byte UUIDv7 BLOBs + `KeysetCursor` + WAL `O(|delta|)` CSR sync shrink the hypergraph DB `>= 8x` while keeping all gates `< 150 ms`.
7. **Titan CLI extensibility — PRPL-native + declarative TOML + language-agnostic stdio JSON-RPC (vs. embedded Lua/LuaJIT):**
   - We evaluated three plugin/hook runtimes for `examples/titan_cli/`:
     - **(a) PRPL-native sandboxed plugins/hooks:** Dogfoods PRPL (`std/json`, `std/os`, `mem.limit`, `for ... cap N`, `pkg.toml` `[capabilities]`), adds zero external runtime bloat, stays statically typed, and runs via `prpl run` or compiled native / `prpl-backend-wasm-lite` artifacts.
     - **(b) Embedded Lua/LuaJIT:** Familiar from Neovim, but links a second C/JIT runtime into `titan`, introduces untyped dynamic scripting, weakens PRPL dogfooding, and complicates static-PIE musl, Windows MinGW/MSVC, and CET/BTI/W^X hardened builds.
     - **(c) Language-agnostic stdio JSON-RPC / subprocess protocol:** Executes external plugins/hooks over newline-delimited JSON-RPC 2.0 / structured stdin-stdout JSON with explicit capability grants, timeouts, and payload caps, letting users write extensions in Lua, Python, Rust, Go, TypeScript, or shell with zero VM bloat inside `titan`.
   - **Decision:** Adopt **(a) PRPL-native plugins/hooks + declarative `titan.toml`/`plugin.toml` + (c) language-agnostic stdio JSON-RPC/command protocol**, rejecting embedded Lua. Pair this with a declarative multi-language `[lsp.<lang>]` registry (feeding live diagnostics into Titan's verifier/falsifier loop), layered TOML settings (`~/.config/titan/settings.toml` < `.titan/settings.toml` < `.titan/settings.local.toml` < env < CLI flags) with schema validation and `/config`, and fail-closed workspace-trust gating plus `--safe-mode` / `--disable-plugins`.

## Risks / Trade-offs

- **[Risk] Static TLS linking increases static-musl binary size** -> Mitigation: Only link static TLS when `module_uses_tls` is true or `--tls=static-*` is requested; pure non-TLS binaries stay unchanged.
- **[Risk] Hermetic `env -i` breaks existing Taskfiles relying on ambient vars** -> Mitigation: Document the safe baseline (`PATH`, `HOME`, `TMPDIR`, `TERM`, `LANG`, `LC_ALL`), support explicit `env:` passthrough, and provide `hermetic: false` (uncacheable) for legacy scripts.
- **[Risk] Large 8.9 scope across 9 workstreams could delay urgent P0/P1 retest fixes** -> Mitigation: Organize `tasks.md` into phased waves starting with Wave 0 (immediate P0/P1 retest fixes + `ChildGuard`/`SOCK_CLOEXEC`/Win32 parity), followed by Hypergraph Gates, Compiler/SIMD, Ecosystem/Hardware, and Docs/Formal waves.
- **[Risk] SQLite Schema v2 migration breaks existing local hypergraph caches** -> Mitigation: Implement automatic idempotent v1→v2 migration and keep `query_plan_guard` tests verifying zero regressions.
- **[Risk] Project-local Titan plugins, hooks, or custom LSP commands could execute untrusted code on repo open** -> Mitigation: Require explicit workspace-trust approval before activating project-local plugins, hooks, or non-builtin LSP commands, enforce declared capability grants + timeouts, and provide `--safe-mode` and `--disable-plugins` kill-switches.

## Migration Plan

1. **Wave 0 (Immediate P0/P1 Retest & Hygiene Fixes):** Land `http_pool.c`/`std_db.c` concurrency fixes, compile-time TLS gate + capability receipt, `prpl-task` hermetic `env -i`, receipt authenticity + sealed-candidate provenance, `ChildGuard` RAII + `SOCK_CLOEXEC` + Win32 `std_fs_ops.c` / `toolchain.rs` UNC fix.
2. **Wave 1 (Hypergraph Regression Gates & SQLite Schema v2):** Wire unified gates (`#1–#8` + requirements-directed closure), Schema v2 + WAL CSR sync + centered `HyperVec` + bidirectional search + `prpl graph debt` + LSP advisories.
3. **Wave 2 (5x–10x Compiler & Lemire SIMD):** Extract thin crates, externalize `libprpl_rt.a`, wire Cranelift direct linking, accelerate `verify-all` to `<= 10 min`, and ship hardware bitset/Eisel-Lemire/FastRange/SIMD UTF-8 kernels.
4. **Wave 3 (MCP, IDE, Distribution & Pluggable Hardware/UI):** Ship `prpl mcp`, TextMate/Tree-sitter/Zed/VS Code/Helix/Neovim, multi-registry distribution, Lavapipe GPU CI, external `boards/*.toml`, Z3 design system, safe `shared_abi`, OTA hypergraph gates, and `prpl-backend-hdl` spike.
5. **Wave 4 (Docs Excellence, Security Hardening & Formal Expansion):** Ship `verify_docs_excellence.py`, 16-chapter Book + 65/65 `std/*` doc-tests, `llmstxt.org`/`agentskills.io`, constant-time AES-GCM + `--fips`, Z3 Proofs `16–25` + CBMC + Quint, and OpenSSF/OSS-Fuzz.
