## ADDED Requirements

### Requirement: Pluggable hardware, GPU, mobile/desktop, and design-system assurance without compiler bloat
PRPL SHALL support `$0` Mesa Lavapipe GPU CI, external schema-validated `boards/*.toml` MCU manifests + QEMU/Renode CI, a pure-PRPL Z3-verified design system (`examples/prpl_design/`), arena-rewound status-code `shared_abi.rs` FFI + 5-OS client CI, opt-in hypergraph `hw:*`/`emb:*`/`ui:*`/`ext:*`/`ota:*` assurance gates, and an isolated `crates/prpl-backend-hdl` SystemVerilog spike without bundling external EDA/mobile toolchains.

#### Scenario: External board manifest validates MCU budgets and emits chip assurance receipt
- **WHEN** a program is built with `--board boards/raspberrypi/rp2350_pico2.toml`
- **THEN** Flash, RAM, stack, and MMIO bounds are validated at compile time and `chip-assurance.json` is emitted with zero bundled vendor SDKs

### Requirement: Fail-closed shared-library export parity and zero-copy multi-buffer typed view ABI in `prpl build --shared` (`PRPL-06`, `PRPL-12`, `SYS-ABI-01`)
`crates/prpl-backend-c11/src/shared_abi.rs` and `shared_call.c` SHALL NEVER silently omit an `export fn` while exiting 0: beyond unary `int[] -> int[]` `prpl_v1_NAME` exports, multi-parameter typed-array `export fn` definitions (e.g., `export fn sq8_dot(a: int[], b: int[]): int`) SHALL be exported in both the generated `.h` header and `.so`/`.dylib` symbol table via a versioned checked borrow-only `prpl_view` / `prpl_status` ABI supporting `I8`/`U32`/`F32`/`I64` multi-buffer views, caller-provided output buffers, scalar returns, unboxed packed array primitives, and explicit alignment/stride/ownership/epoch validation (failing closed on invalid layouts), OR fail closed at compile time with an explicit shared-ABI diagnostic naming the unsupported export signature.

#### Scenario: Multi-buffer typed-array `export fn` passes zero-copy layout validation or fails closed at build time
- **WHEN** `prpl build --shared` compiles a module containing multi-arg typed-array `export fn` signatures and a C harness exercises valid `mmap`/caller-owned buffers plus invalid alignment/stride/overlap/bounds layouts
- **THEN** valid calls execute without boxing/copying matching `.h` and `nm -D`, invalid layouts fail closed with explicit `prpl_status` error codes, and unsupported export signatures fail at compile time with an explicit diagnostic

### Requirement: 3-Tier zero-budget GitHub Actions GPU verification across Linux, Windows, and macOS
`.github/workflows/gpu-ci.yml` (`workflow_dispatch`-only, 40-char SHA pinned) SHALL execute Tier 1 static/cross-ISA checks (`spirv-val`, `naga-cli` WGSL, `ptxas` `sm_52/80/89/90`, freestanding `clang-18` HIP HSACO `gfx90a/942/1100`, and `macos-15` compile-only MSL), Tier 2 deterministic software-GPU compute execution parity (Linux host-native Mesa Lavapipe, Linux headless Chromium WebGPU Dawn/SwiftShader, and Windows DX12 WARP), and SHALL provide an opt-in Tier 3 real-hardware smoke runner (`workflow_dispatch`-only self-hosted GPU or Modal Starter free tier, never `pull_request`).

#### Scenario: Zero-budget GPU CI validates SPIR-V, WGSL, PTX, HIP, and software-GPU compute parity
- **WHEN** `.github/workflows/gpu-ci.yml` runs via `workflow_dispatch` on free GitHub-hosted runners
- **THEN** Lavapipe, Chromium WebGPU, and Windows DX12 WARP compute dispatches match PRPL VM bit-for-bit, `ptxas`/`clang-18` HIP/`xcrun metal` compile cleanly, and `gpu-ci-receipt.json` is emitted
