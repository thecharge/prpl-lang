## ADDED Requirements

### Requirement: Complete 7-preset MCU board support and physical HIL verification harness (`Gap 16`)
The repository SHALL ship concrete board examples, board-support linker scripts, startup stubs, and a `scripts/hil_mcu_verify.sh` harness covering **all seven declared MCU presets** (`esp32c3`, `esp32c6`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`, `ch32v307` — closing the 4-examples-for-7-presets mapping gap). Emulation (QEMU) receipts and physical-board HIL receipts SHALL be recorded and labeled separately.

#### Scenario: Bare-metal firmware builds linked ELF/UF2/BIN for all 7 presets with zero OS/heap symbols (`B18a`)
- **WHEN** `prpl build --mcu <preset> examples/embedded_mcu/<board>.prpl` runs for each of the 7 declared MCU presets
- **THEN** the compiler emits a linked flashable image (`elf`/`bin`/`uf2`) with `.text`/`.rodata`/`.bss` size report and zero `malloc`/`free`/`open`/`socket` symbols.

#### Scenario: Physical board run reports deterministic UART/RTT checksum (`B18a`)
- **WHEN** `scripts/hil_mcu_verify.sh --mcu <preset> --port <dev>` flashes a connected physical board, feeds the fixed sensor sequence, resets, and replays
- **THEN** the board boots, runs the PRPL fixed-slab loop, prints the expected deterministic checksum matching host arithmetic over UART/RTT, and records board ID, firmware hash, flash/stack usage, cycles, and reset count under `benchmarks/hil/` (marking any unattached board explicitly `BLOCKED`, never `PASS`).

### Requirement: Live GPU runtime execution with reconciled precision contract (`Gap 16`)
The `prpl-backend-gpu` crate and `scripts/hil_gpu_verify.sh` harness SHALL execute compiled `@gpu` kernels (`examples/13_gpu_kernel.prpl`, `examples/27_gpu_multi_kernel.prpl`) across lengths `1`, `255`, `256`, `257`, and `1,048,577` on real hardware Vulkan/WebGPU (`wgpu`) or CUDA drivers. Precision verification SHALL reconcile integer and floating rules explicitly:
- Integer outputs MUST match the CPU oracle bit-for-bit.
- Floating-point outputs MUST satisfy `|gpu - cpu| <= 1e-6` with identical `NaN`/signed-zero classification.
- Software fallback or unavailable-device runs MUST be reported separately and never counted as hardware GPU qualification.

#### Scenario: Live GPU compute dispatch matches CPU oracle and flags fallback (`B19a`)
- **WHEN** `prpl run --gpu` executes `examples/13_gpu_kernel.prpl` and `examples/27_gpu_multi_kernel.prpl` on a real GPU adapter (and a negative control runs with an unavailable device)
- **THEN** the hardware run records device, driver, kernel hash, upload/kernel/readback timings, and numerical error `<= 1e-6` against CPU; the unavailable-device control reports explicit error or labeled software fallback without claiming hardware dispatch.
