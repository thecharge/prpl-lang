## Context

PRPL `v1.0.0-alpha.1` is shipped, archived under `openspec/changes/archive/2026-12-13-deliver-compiled-prpl/`, and live at `https://prpl.sndv.xyz/`. All 25 Rust crates, C11/VM/WASM/Cranelift/GPU/SMT backends, Browser WASM-JIT IDE, 23 GoF patterns, `prpl-grep` (54/54), `prpl-jq` (40/40, 5.72 GiB GH Archive verified), `http.serve` (plain TCP), `prpl dap` (VM), and git auto-hydration are complete and passing.

`deliver-prpl-beta` targets `v1.0.0-beta.1` by closing the six real-world gaps separating alpha from production beta: live TLS HTTP, real SQLite/PostgreSQL drivers, multi-OS/arch prebuilt release tarballs, physical MCU/GPU HIL harnesses, native C11 DWARF debugging + `sndv.xyz` static package index, and external `B-PER-1`/`B-PER-2` empirical studies.

## Goals / Non-Goals

**Goals:**
- Keep 100% MIT / Apache-2.0 / BSD / ISC license compliance (`cargo deny check` green) and zero runtime GC.
- Preserve byte-for-byte VM == native C11 parity on every new `std/http` and `std/db` capability, including ASan/UBSan/LSan cleanliness.
- Keep zero-config offline `@unit` test isolation (`E043` / `testing.mock`) untouched while enabling real network/DB/GPU execution in `@integration`, `@e2e`, and production binaries.
- Keep all embedded (`no_std`) and Browser WASM targets compiling cleanly with zero unsupported-syscall regressions.

**Non-Goals:**
- Full HTTP/2 or HTTP/3 multiplexing in `beta` (HTTP/1.1 + TLS 1.2/1.3 covers production APIs and reverse-proxy deployments cleanly).
- ORM / query-builder abstractions in `std/db` (explicit parameterized SQL with compile-time `E040` taint checking is the PRPL design).
- Running hosted multi-tenant SaaS infrastructure for the package registry (a static Git/CDN index under `prpl.sndv.xyz/registry/` has zero server ops and cryptographic reproducibility).

## Decisions

### 1. TLS Strategy (`std/http`)
- **Decision:** Use `rustls` (pure-Rust MIT/Apache-2.0, bundled Mozilla root CAs via `webpki-roots`) in `prpl-vm`, and **BearSSL** or **mbedTLS** (Apache-2.0 / MIT-compatible, tiny static C library) OR a tiny vendored C TLS shim compiled by `zig cc` for native C11 binaries — opt-in linked ONLY when a program imports `std/http` so `prpl-grep`/`prpl-jq`/embedded binaries keep zero extra bytes!
- **Rationale:** Zero dynamic OpenSSL version mismatch across Linux distros, tiny static binary footprint, clean `cargo deny` license audit.
- **Alternative considered:** Linking system `libssl.so` — rejected because it breaks static zero-dependency musl binaries.

### 2. SQLite & PostgreSQL Strategy (`std/db`)
- **Decision:** Bundle public-domain SQLite amalgamation (`sqlite3.c` / `sqlite3.h`) compiled on demand ONLY when a C11 program imports `std/db`, paired with `rusqlite` (`bundled` feature) in `prpl-vm`; implement PostgreSQL v3 extended-query wire protocol directly in pure C11 + Rust (TCP + optional TLS `SSLRequest` upgrade) with zero libpq dependency.
- **Rationale:** Zero external shared-library dependencies, exact C11/VM SQLite behavior, clean static musl linking, and small auditable Postgres wire driver.

### 3. Multi-Platform Release Matrix
- **Decision:** Cross-compile `linux-x86_64` and `linux-aarch64` static musl binaries from Linux via `cargo` + `zig cc` (verified with `qemu-aarch64-static`), build `windows-x86_64` via `x86_64-pc-windows-gnu` (verified via Wine or Windows host), and document/run `macos-arm64` native build script (`scripts/package_release.sh --target ...`) with uniform `SHA256SUMS.txt` + CycloneDX SBOM merging.
- **Rationale:** Matches the repo's local-first, zero-GitHub-Actions release discipline.

### 4. Native C11 DWARF Debugging (`prpl dap`)
- **Decision:** Emit `#line <prpl_line> "<prpl_file>"` in `crates/prpl-backend-c11` when `BuildOptions.debug_info == true`, compile with `-g -O0`, and implement a `NativeDapSession` in `crates/prpl-lsp/src/dap_native.rs` driving `gdb --interpreter=mi3` (with `lldb-dap` fallback).
- **Rationale:** Standard DWARF line tables make breakpoints, stepping, and backtraces map directly to `.prpl` source lines without writing a custom ptrace engine.

### 5. Static Package Index (`prpl.sndv.xyz/registry/`)
- **Decision:** Host a Git-versioned static index (`index/<first2>/<name>.json`) served directly from `gh-pages` at `https://prpl.sndv.xyz/registry/`, containing version metadata, Git repo + pinned commit SHA, tarball SHA-256, and maintainer signature.
- **Rationale:** Zero backend servers, works with existing Cloudflare + GitHub Pages hosting, and integrates natively with `prpl-pkg`'s existing MVS + `prpl.lock` verifier.

## Risks / Trade-offs

- **Binary size growth if TLS/SQLite link unconditionally** → Mitigation: Emit/link SQLite and TLS runtime units ONLY when `module.uses_std("db")` or `module.uses_std("http")`, keeping `prpl-grep` (~121 KB), `prpl-jq` (~124 KB), and MCU binaries untouched.
- **Cross-compiling vendored Z3 (`z3-sys`) for macOS/Windows/ARM64** → Mitigation: Isolate Z3 cross-toolchain flags in `scripts/cross_build.sh`, test `linux-aarch64` under `qemu-aarch64-static`, and fall back to host-native builds where C++ SDK headers are required (macOS SDK).
- **Hardware-in-the-loop (MCU/GPU) tests require physical hardware not always attached** → Mitigation: Split every HIL suite into (a) always-run offline build/symbol/SPIR-V validation tests and (b) explicit `--hil` hardware-attached runs whose captured results commit under `benchmarks/hil/`.
- **External 1B LLM & 5-learner studies depend on local model weights and human participants** → Mitigation: Ship 100% automated harness & scoring scripts (`benchmarks/llm_1b/`) so running once weights are present produces a reproducible verified report, and provide structured protocol sheets for `B-PER-1`.
