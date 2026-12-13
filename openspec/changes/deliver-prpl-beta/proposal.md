## Why

PRPL `v1.0.0-alpha.1` shipped the complete compiled language, CLI, Browser WASM-JIT IDE, 23 GoF design patterns, `prpl-grep`, `prpl-jq` (verified on 5.72 GiB public GH Archive JSON), and live documentation at `https://prpl.sndv.xyz/`.
To graduate PRPL from alpha to production-ready `v1.0.0-beta.1`, we must close the remaining real-world runtime, driver, cross-platform binary, hardware-in-the-loop, native debugging, and external validation gaps identified at alpha sign-off.

## What Changes

1. **Real `std/http` Client & Native TLS (`http-and-tls`)**
   - Upgrade `std/http` (`http.get`, `http.post`, `http.put`, `http.delete`, `http.request`, `http.serve`) from offline mock / plain-TCP-only to real outbound HTTP/1.1 + TLS (`https://`) client requests and optional TLS termination in `http.serve`, while preserving offline `testing.mock` isolation in `@unit` tests and taint tracking (`E040`/`E043`).
2. **Real `std/db` Drivers (`sql-database-drivers`)**
   - Back `std/db` (`db.open`, `db.query`, `db.query_with`, `db.exec`, `db.close`, transactions) with real embedded zero-dependency SQLite (bundled C amalgamation for C11 + Rust VM parity) and PostgreSQL wire-protocol support, enforcing compile-time SQL injection taint rules (`E040`) and capability gating (`db = true`).
3. **Multi-OS & Multi-Arch Prebuilt Release Tarballs (`multi-platform-releases`)**
   - Extend reproducible release packaging (`scripts/package_release.sh` & `scripts/install.sh`) to build, checksum, SBOM-attest, and smoke-test prebuilt standalone archives for `linux-x86_64`, `linux-aarch64`, `macos-arm64`, and `windows-x86_64` (including `prpl`, `prpl-grep`, and `prpl-jq`).
4. **Hardware-in-the-Loop MCU & GPU Validation (`hardware-hil-validation`)**
   - Provide automated hardware flashing, serial/RTT telemetry harness, and live verification kits for physical `ESP32-C3`/`ESP32-C6`, `STM32F4`/`STM32H7`, `RP2040`, and `WCH CH32V` boards, plus live Vulkan/CUDA/WebGPU runtime execution tests for `@gpu` kernels comparing GPU outputs against the CPU oracle.
5. **Native C11 DWARF Debugging & Lightweight `sndv.xyz` Package Index (`native-dap-and-registry`)**
   - Extend `prpl dap` with native compiled-binary debugging via DWARF line/variable metadata (`-g` source maps from `.prpl` lines into emitted C11 `#line` directives + GDB/LLDB MI bridge), and deliver a static git-backed package index schema + client integration under `sndv.xyz` (`pkg.sndv.xyz` or `prpl.sndv.xyz/registry/`).
6. **External Benchmarks & Usability Studies (`external-validation-studies`)**
   - Complete the carried-over alpha task `9.8`: run the pinned 1B-model 50-task constrained-decoding benchmark (`Qwen2.5-1.5B-Instruct` & `Llama-3.2-1B-Instruct` on `llama.cpp` + `llguidance`, `B-PER-2` ≥ 80% pass rate) and publish the 5-learner 15m/2h usability study report (`B-PER-1`), plus update E2E-generated docs and `v1.0.0-beta.1` release notes.

## Capabilities

### New Capabilities
- `http-and-tls`: Real outbound HTTP/1.1 + HTTPS/TLS client (`http.get`/`post`/`put`/`delete`/`request`) and TLS-capable `http.serve` across VM and C11 with mockable unit-test isolation and taint tracking.
- `sql-database-drivers`: Live embedded SQLite and PostgreSQL drivers for `std/db` with parameterized taint-safe `db.query_with`/`db.exec`, transactions, and C11/VM byte-for-byte parity.
- `multi-platform-releases`: Reproducible prebuilt release packaging and installer matrix for `linux-x86_64`, `linux-aarch64`, `macos-arm64`, and `windows-x86_64`.
- `hardware-hil-validation`: Automated flashing, memory/cycle telemetry, and GPU execution harnesses verifying real MCU boards (ESP32, STM32, WCH, RP2040) and live Vulkan/CUDA/WebGPU devices.
- `native-dap-and-registry`: `#line`-mapped DWARF debugging in `prpl dap` for native C11 binaries plus a signed static/git-backed package index under `sndv.xyz`.
- `external-validation-studies`: Pinned 1B-model constrained-decoding benchmark (`B-PER-2`) and 5-learner usability study (`B-PER-1`) with published reproducible reports.

### Modified Capabilities
- `package-and-toolchain-ecosystem`: Extend `prpl-stdlib` (`std/http`, `std/db`), `prpl-pkg` (static index client for `sndv.xyz`), and `prpl-lsp` (`prpl dap` native DWARF mode).
- `backend-facade-and-targets`: Emit C11 `#line` directives mapping back to `.prpl` source files for DWARF debugging, wire SQLite/TLS static linking in C11, and expand multi-target release verification.

## Impact

- **Crates affected:** `prpl-stdlib`, `prpl-check`, `prpl-vm`, `prpl-backend-c11`, `prpl-backend-gpu`, `prpl-lsp`, `prpl-pkg`, `prpl-cli`, `prpl-config`.
- **Examples & Benchmarks:** New live SQLite/Postgres service example, HTTPS client/server example, HIL MCU flash scripts, live GPU runner, and `B-PER-1`/`B-PER-2` reports.
- **Release & Docs:** E2E-generated docs updated via `doc_gen_e2e` and `prpl doc`, published to `https://prpl.sndv.xyz/` and released as `v1.0.0-beta.1` (all MIT/permissive dependencies verified by `cargo deny`).
