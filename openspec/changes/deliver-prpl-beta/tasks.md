## 1. Real `std/http` Client & Native TLS

- [ ] 1.1 Update `prpl-stdlib` (`HTTP_MEMBERS`) and `prpl-check` taint/capability rules for `http.post`, `http.put`, `http.delete`, `http.request`, and `http.serve_tls` (preserving `E040` taint on response bodies and `E043` unit-test mock enforcement)
- [ ] 1.2 Implement live HTTP/1.1 + `rustls` TLS 1.2/1.3 outbound client (`http.get`/`post`/`put`/`delete`/`request` with timeouts, custom headers, redirect caps, cert verification) and `http.serve_tls` in `prpl-vm` (guarded for `wasm32`)
- [ ] 1.3 Implement live HTTP/1.1 + static TLS (BearSSL/mbedTLS conditionally linked ONLY when `std/http` is imported) outbound client and `http.serve_tls` in `prpl-backend-c11/c_src/std_system.c` (keeping `prpl-grep`/`prpl-jq`/embedded binaries zero-bloat)
- [ ] 1.4 Add `examples/https_client_server/` package + live loopback HTTP & self-signed-CA HTTPS E2E parity tests (VM == C11 under ASan/UBSan + 100% `prpl mutate` score)

## 2. Real `std/db` Drivers (Embedded SQLite + PostgreSQL)

- [ ] 2.1 Update `prpl-stdlib` (`DB_MEMBERS`) and `prpl-check` (`[capabilities] db = true`, `E040` SQL taint gate) for `db.open`, `db.close`, `db.query`, `db.query_with`, `db.exec`, `db.begin`, `db.commit`, and `db.rollback`
- [ ] 2.2 Implement embedded SQLite driver in `prpl-vm` (`rusqlite` bundled) and native C11 (`sqlite3.c` amalgamation compiled/linked conditionally ONLY when `std/db` is imported) with deterministic typed record rows and `defer db.close` cleanup
- [ ] 2.3 Implement PostgreSQL v3 extended-query wire-protocol driver (`Parse`/`Bind`/`Execute` over TCP + optional TLS `SSLRequest`) in `prpl-vm` and native C11 with zero `libpq` shared-library dependency
- [ ] 2.4 Add `examples/sqlite_notes_api/` (SQLite + `http.serve` JSON REST service) and E2E tests proving SQLite CRUD, transaction rollback, VM == C11 parity under ASan/LSan, `E040` injection rejection, and optional live Postgres integration test

## 3. Multi-OS & Multi-Arch Prebuilt Release Tarballs

- [ ] 3.1 Extend `scripts/package_release.sh` with `--target` matrix support for `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `aarch64-apple-darwin`, and `x86_64-pc-windows-gnu` (packaging `prpl`, `prpl-grep`, `prpl-jq`, `LICENSE`, man page, SBOM, SLSA provenance, and unified `SHA256SUMS.txt`)
- [ ] 3.2 Build and verify `linux-aarch64` static musl tarballs locally via `zig cc` + `qemu-aarch64-static` smoke tests (`prpl about`, `prpl check`, `prpl-grep` 54/54, `prpl-jq` 40/40)
- [ ] 3.3 Build and verify `windows-x86_64` PE release archive (`x86_64-pc-windows-gnu` + `scripts/install.ps1` SHA-256 verifier) and upgrade `scripts/install.sh` for OS/arch auto-detection (`linux-x86_64`, `linux-aarch64`, `macos-arm64`) with mandatory SHA-256 verification tests

## 4. Hardware-in-the-Loop MCU & GPU Validation

- [ ] 4.1 Add board linker scripts, startup stubs, and linked ELF/BIN/UF2 output support for `prpl build --mcu esp32c3|esp32c6|stm32f4|stm32h7|rp2040|ch32v003|ch32v307` with automated `.text`/`.rodata`/`.bss` size reporting and zero-heap/zero-syscall `nm` verification
- [ ] 4.2 Build `scripts/hil_mcu_verify.sh` flashing & UART/RTT checksum capture harness (`espflash`, `probe-rs`, `picotool`, `wlink`) and record physical board verification runs under `benchmarks/hil/`
- [ ] 4.3 Add real GPU compute runtime dispatch (`wgpu` Vulkan/Metal/DX12 + optional CUDA PTX loader) in `prpl-backend-gpu` / `prpl run --gpu` and `scripts/hil_gpu_verify.sh` verifying `examples/13_gpu_kernel.prpl` and `examples/27_gpu_multi_kernel.prpl` match the CPU oracle within `1e-6`

## 5. Native C11 DWARF Debugging & Lightweight `sndv.xyz` Package Index

- [ ] 5.1 Add `-g` / `BuildOptions.debug_info` flag to `prpl build` and emit accurate `#line <prpl_line> "<prpl_file>"` source-map directives in `crates/prpl-backend-c11`
- [ ] 5.2 Extend `prpl dap` (`crates/prpl-lsp/src/dap.rs` + `dap_native.rs`) and `editors/vscode-prpl/` to support `"mode": "native"` bridging DAP breakpoints, stepping, stack frames, and variables via `gdb --interpreter=mi3` / `lldb-dap`, verified by `dap_native_e2e.rs`
- [ ] 5.3 Define the signed static package index schema (`registry/index/<p2>/<name>.json`), implement `prpl-pkg` static index client + `prpl publish --index`, publish initial std/example packages to `site/registry/` (`https://prpl.sndv.xyz/registry/`), and verify end-to-end resolution + offline cache + SHA-256 tamper rejection

## 6. External Benchmarks & Usability Studies (`B-PER-1` & `B-PER-2`)

- [ ] 6.1 Build the reproducible 50-task 1B-model constrained-decoding benchmark harness (`benchmarks/llm_1b/` targeting `Qwen2.5-1.5B-Instruct` & `Llama-3.2-1B-Instruct` with `llama.cpp` + `llguidance` + `prpl.gbnf`), run all 50 tasks, and record `benchmarks/llm_1b/results/report.json` (`>= 80%` pass target, `B-PER-2`)
- [ ] 6.2 Execute the 5-learner 15-minute / 2-hour usability study (`B-PER-1`), publish `docs/guides/usability-study.md`, and resolve any top P0/P1 diagnostic or syntax friction findings

## 7. Beta Quality Gate, E2E Docs, Mutation Audit & `v1.0.0-beta.1` Release

- [ ] 7.1 Bump workspace & site version to `1.0.0-beta.1`, regenerate all E2E docs (`doc_gen_e2e`, `prpl doc --readme`, `prpl doc docs/books_doc_test.prpl`), rebuild Browser WASM + `site/` (0 broken links, STE + Mermaid + Playwright E2E green), and re-record demo videos
- [ ] 7.2 Run full verification gate (`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny check`, `prpl mutate` on all new beta examples, ASan/UBSan/LSan on HTTP/TLS/SQLite/DWARF binaries, and `publish_pages.sh --dry-run`) before cutting `v1.0.0-beta.1`
