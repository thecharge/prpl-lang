## ADDED Requirements

### Requirement: Hardware-in-the-loop MCU flashing and verification harness
The repository SHALL ship reproducible board-support linker scripts, startup stubs, and a `scripts/hil_mcu_verify.sh` harness supporting physical flashing and UART/RTT pass-marker verification for `esp32c3`, `esp32c6`, `stm32f4`, `stm32h7`, `rp2040`, and `ch32v003`/`ch32v307` boards.

#### Scenario: Bare-metal firmware builds linked ELF/UF2/BIN with zero heap/OS symbols
- **WHEN** `prpl build --mcu <preset> examples/embedded_mcu/<board>.prpl` runs for any supported MCU preset
- **THEN** the compiler emits a linked firmware image with `.text`/`.rodata`/`.bss` size report, zero `malloc`/`free`/`open`/`socket` symbols, and a valid flashable image (`elf`/`bin`/`uf2`) ready for `espflash`/`probe-rs`/`picotool`/`wlink`.

#### Scenario: Physical board run reports deterministic PASS over serial/RTT
- **WHEN** `scripts/hil_mcu_verify.sh --mcu <preset> --port <dev>` flashes a connected board
- **THEN** the board boots, runs the PRPL fixed-slab loop, prints the expected deterministic telemetry checksum over UART/RTT, and records the hardware test artifact under `benchmarks/hil/`.

### Requirement: Live GPU runtime execution and CPU-oracle numerical parity
The `prpl-backend-gpu` crate and `scripts/hil_gpu_verify.sh` harness SHALL execute compiled `@gpu` kernels (`examples/13_gpu_kernel.prpl`, `examples/27_gpu_multi_kernel.prpl`) on real hardware Vulkan/WebGPU (`wgpu`) or CUDA drivers and verify numerical equivalence against the CPU oracle within IEEE-754 tolerance (`<= 1e-6`).

#### Scenario: Live GPU compute dispatch matches CPU reference output
- **WHEN** a host with a Vulkan, Metal, DX12, or CUDA GPU runs `prpl run --gpu examples/13_gpu_kernel.prpl`
- **THEN** the runtime uploads input buffers, dispatches the compiled SPIR-V/WGSL/PTX kernel, reads back output buffers, and asserts exact numerical parity against CPU execution.
