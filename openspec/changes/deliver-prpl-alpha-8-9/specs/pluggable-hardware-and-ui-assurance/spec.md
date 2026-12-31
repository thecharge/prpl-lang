## ADDED Requirements

### Requirement: Pluggable hardware, GPU, mobile/desktop, and design-system assurance without compiler bloat
PRPL SHALL support `$0` Mesa Lavapipe GPU CI, external schema-validated `boards/*.toml` MCU manifests + QEMU/Renode CI, a pure-PRPL Z3-verified design system (`examples/prpl_design/`), arena-rewound status-code `shared_abi.rs` FFI + 5-OS client CI, opt-in hypergraph `hw:*`/`emb:*`/`ui:*`/`ext:*`/`ota:*` assurance gates, and an isolated `crates/prpl-backend-hdl` SystemVerilog spike without bundling external EDA/mobile toolchains.

#### Scenario: External board manifest validates MCU budgets and emits chip assurance receipt
- **WHEN** a program is built with `--board boards/raspberrypi/rp2350_pico2.toml`
- **THEN** Flash, RAM, stack, and MMIO bounds are validated at compile time and `chip-assurance.json` is emitted with zero bundled vendor SDKs

### Requirement: 3-Tier zero-budget GitHub Actions GPU verification across Linux, Windows, and macOS
`.github/workflows/gpu-ci.yml` (`workflow_dispatch`-only, 40-char SHA pinned) SHALL execute Tier 1 static/cross-ISA checks (`spirv-val`, `naga-cli` WGSL, `ptxas` `sm_52/80/89/90`, freestanding `clang-18` HIP HSACO `gfx90a/942/1100`, and `macos-15` compile-only MSL), Tier 2 deterministic software-GPU compute execution parity (Linux host-native Mesa Lavapipe, Linux headless Chromium WebGPU Dawn/SwiftShader, and Windows DX12 WARP), and SHALL provide an opt-in Tier 3 real-hardware smoke runner (`workflow_dispatch`-only self-hosted GPU or Modal Starter free tier, never `pull_request`).

#### Scenario: Zero-budget GPU CI validates SPIR-V, WGSL, PTX, HIP, and software-GPU compute parity
- **WHEN** `.github/workflows/gpu-ci.yml` runs via `workflow_dispatch` on free GitHub-hosted runners
- **THEN** Lavapipe, Chromium WebGPU, and Windows DX12 WARP compute dispatches match PRPL VM bit-for-bit, `ptxas`/`clang-18` HIP/`xcrun metal` compile cleanly, and `gpu-ci-receipt.json` is emitted
