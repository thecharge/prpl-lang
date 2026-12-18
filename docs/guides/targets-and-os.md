# Targets, OS Interop, SIMD, GPU & Embedded MCUs

PRPL compiles one language across desktop OSes, SIMD CPUs, GPUs, WebAssembly, and bare-metal microcontrollers.

```mermaid
flowchart TD
  PIR["PRPL Typed PIR"] --> CPU["Desktop & Server (Linux / macOS / Windows / BSD)"]
  PIR --> GPU["GPU Kernels (SPIR-V / PTX / WGSL)"]
  PIR --> MCU["Bare-Metal MCUs (RP2040 / STM32 / ESP32 / WCH)"]
  PIR --> WASM["WebAssembly (WASM-SIMD128 / Browser JIT)"]
  PIR --> Dist["Distributed @stage TCP + W3C OTel"]
```

## Cross-OS Interop & Native Sandboxes

`runtime/c11/prpl_os.h` and `runtime/c11/prpl_sandbox.c` provide unified threading, clocks, RSS, sockets, and sandboxes.

| Target OS | `--target` Flag | Native Kernel Sandbox |
| --- | --- | --- |
| Linux x86_64 / ARM64 | `linux-x86_64`, `linux-aarch64` | Landlock LSM + seccomp-bpf |
| macOS ARM64 / x86_64 | `macos-aarch64`, `macos-x86_64` | Apple Seatbelt (`sandbox_init`) |
| Windows x86_64 | `windows-x86_64` | Win32 Job Object + memory cap |
| FreeBSD x86_64 | `freebsd-x86_64` | Capsicum (`cap_enter`) |
| OpenBSD x86_64 | `openbsd-x86_64` | `pledge` + `unveil` |

Cross-compile from Linux for Linux ARM64, macOS, and Windows with `zig cc` installed.
FreeBSD and OpenBSD targets need a target sysroot when cross-compiling from Linux.

```bash
prpl build --target windows-x86_64 examples/01_hello.prpl -o out/hello.exe
prpl build --target macos-aarch64 examples/01_hello.prpl -o out/hello-mac
prpl build --target linux-aarch64 examples/01_hello.prpl -o out/hello-arm64
```

## SIMD Acceleration

PRPL vectorizes memory scanning and slab probing across CPU and WASM architectures.

- x86_64: AVX2 32-byte and SSE2 16-byte `memchr`, `memmem`, case-folded search, and slab probing.
- ARM64: NEON 16-byte horizontal vector scans.
- WebAssembly: `-msimd128` vector lowering.

## GPU Multi-Kernel Compute (`@gpu`)

Compile every `@gpu` function in a file to SPIR-V, NVIDIA PTX, and WebGPU WGSL.

```bash
prpl build --backend gpu --gpu-format spirv examples/27_gpu_multi_kernel.prpl -o out/kernels.spv
prpl build --backend gpu --gpu-format ptx examples/27_gpu_multi_kernel.prpl -o out/kernels.ptx
prpl build --backend gpu --gpu-format wgsl examples/27_gpu_multi_kernel.prpl -o out/kernels.wgsl
```

## Real Embedded Microcontrollers (`--mcu`)

Compile zero-heap, zero-OS-syscall freestanding C11 object files with fixed static arenas and loop rewinds.

| `--mcu` Preset | Silicon Family | Architecture & ABI |
| --- | --- | --- |
| `rp2040` | Raspberry Pi RP2040 | ARM Cortex-M0+ (`thumb-freestanding-eabi`) |
| `stm32f4` | STMicroelectronics STM32F4 | ARM Cortex-M4F (`thumb-freestanding-eabihf`) |
| `stm32h7` | STMicroelectronics STM32H7 | ARM Cortex-M7 (`thumb-freestanding-eabihf`) |
| `esp32c3` | Espressif ESP32-C3 | RISC-V RV32IMC (`riscv32-freestanding`) |
| `esp32c6` | Espressif ESP32-C6 | RISC-V RV32IMAC (`riscv32-freestanding`) |
| `ch32v003` | WCH CH32V003 | RISC-V RV32EC (`riscv32-freestanding`) |
| `ch32v307` | WCH CH32V307 | RISC-V RV32IMACF (`riscv32-freestanding`) |

Build a freestanding object file and verify zero OS syscalls with `nm`.

```bash
prpl build --mcu rp2040 examples/embedded_mcu/rp2040_pid_controller.prpl -o out/rp2040.o
prpl build --mcu stm32f4 examples/embedded_mcu/stm32f4_sensor_filter.prpl -o out/stm32f4.o
prpl build --mcu esp32c3 examples/embedded_mcu/esp32c3_telemetry_node.prpl -o out/esp32c3.o
prpl build --mcu ch32v003 examples/embedded_mcu/wch_ch32v_pwm_control.prpl -o out/ch32v003.o
```

Link the emitted `.o` file with your vendor startup code (`pico-sdk`, `STM32Cube`, `ESP-IDF`, or `ch32v003fun`).

Read-only Linux binaries need Landlock ABI 3 or later. They stop before running user code when enforcement fails.
