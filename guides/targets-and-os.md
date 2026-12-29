# Targets, OS Interop, SIMD, GPU & Embedded MCUs

Start with the artifact you need. A processor can run an executable that matches its operating system and architecture.
A GPU kernel needs a host program. A microcontroller object needs startup code and a linker script.
Run the examples from the checkout with the matching compiler on your path. Create an empty `out` directory first.

```mermaid
flowchart TD
  Build["prpl build"] -->|--target| CPU["Executable for the selected system"]
  Build -->|--backend gpu| GPU["Kernel for a host program"]
  Build -->|--mcu| MCU["Object for a firmware linker"]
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

## Choosing a WebAssembly runtime

| Build target | Output | Run it with |
| --- | --- | --- |
| `wasm32-wasip1` or `wasm32-wasi` | Preview 1 core module with `_start` | A Preview 1 host such as Node's WASI API |
| `wasm32-wasip2` | Preview 2 command component exporting `wasi:cli/run` | A component host such as Wasmtime |
| `wasm32-unknown-unknown` | Freestanding core module with `prpl_main` and output accessors | A browser or JavaScript host |

```bash
prpl build examples/01_hello.prpl --target wasm32-wasip2 -o out/hello.wasm
wasmtime run out/hello.wasm
```

The LLVM backend checks the program's core imports against its capabilities before
embedding the [WASI command adapter](https://docs.rs/wasi-preview1-component-adapter-provider/29.0.1/wasi_preview1_component_adapter_provider/).
The import list describes the core program. The reported byte count and SHA-256
describe the final file. A Preview 1 replay of the inner module checks program
output. To check Preview 2, run the complete file through a component host.

Use Preview 1 if your caller needs PRPL's numeric exit codes. A runtime fault
returns 2 there. The stable [Preview 2 exit interface](https://github.com/WebAssembly/wasi-cli/blob/v0.2.3/wit/exit.wit)
reports success or failure. The [command adapter](https://github.com/bytecodealliance/wasmtime/blob/v29.0.1/crates/wasi-preview1-component-adapter/src/lib.rs#L2133-L2142)
maps any nonzero code to failure. Wasmtime returns 1 for that failure.
Both targets preserve the fault text on standard error.

Run `scripts/verify_wasm_targets.sh` to check the same programs in Wasmtime
and Chromium. The script compares both output streams and the expected exit
status for each target with the VM result.

## SIMD Acceleration

### Watch a dot product switch instructions

A dot product multiplies matching entries and adds the products.
Single instruction, multiple data (SIMD) means one CPU instruction works on several pairs together.
What happens if there is one pair left?

Use the alpha.8 checkout on Linux x86-64 with Python 3, Rust, GCC and GNU binutils.
The example in `tests/language/array_simd.prpl` uses two arrays of signed bytes.
It starts the first slice at index one and the second at index three.
The first number on each output line is their dot product.

```bash
cargo build --locked -p prpl-cli
target/debug/prpl run --vm --level 2 tests/language/array_simd.prpl
python3 -B tests/hooks/test_array_simd.py target/debug/prpl Packed.test_simd_lesson -v
```

The test builds the generated C twice. The first build records function entries.
The second measures calls without recording them. It checks the machine instructions inside each kernel with `objdump`.
Read each `trace` row as length, host tier, pairs per block, remaining pairs and result.

| Input pairs | Kernel on the measured tier 3 host | Complete blocks | Remaining pairs | Result |
| ---: | --- | ---: | ---: | ---: |
| 15 | Scalar multiply (`imul`) | 0 | 15 | −1475 |
| 16 | AVX2 (`vpmaddwd`) | 1 | 0 | −2456 |
| 32 | AVX-512 (`vpmaddwd`) | 1 | 0 | 296 |
| 64 | VNNI (`vpdpbusd`) | 1 | 0 | 1714 |
| 65 | VNNI followed by scalar multiply | 1 | 1 | 1654 |

At length 65 the last pair is −60 and 1. Adding their product changes 1714 to 1654.
The scalar loop handles this remainder, called the tail. Compare the rows for 16 and 17 to see another tail.
The dispatcher checks CPU features and register support before choosing a kernel.
Tier 2 stops at AVX-512, tier 1 at AVX2. Tier −1 uses the scalar loop throughout.
Your block counts can change. The results should match.

The probe fills two stack arrays once and borrows their storage until it returns.
Both timers exclude filling the arrays, compiling and starting the process.
Neither loop copies the input. Each `time` row reports mean nanoseconds per call over 100,000 calls.
For 65 pairs one run took 32.76 ns with scalar code and 4.86 ns with dispatch.
For 15 pairs it took 7.74 and 7.87 ns. These numbers describe this small loop on one machine.
For a separate example with shared storage, follow the [Arrow reader](ffi-and-interop.md#watch-the-last-reader-release-a-column).

### Force the scalar dot product

The next program multiplies 129 pairs and sums the squares of the first list.
Use GCC to disable both PRPL's packed kernels and compiler vectorization for this comparison.

```bash
work=$(mktemp -d)
target/debug/prpl build --level 2 --emit-c tests/language/product_lanes.prpl -o "$work/product.c"
gcc -std=c11 -O3 -DPRPL_FORCE_SCALAR -fno-tree-vectorize "$work/product.c" -pthread -lm -o "$work/product"
"$work/product"
```

```text
3820 658889
```

Remove `-DPRPL_FORCE_SCALAR` to restore the x86 dispatcher. Compare the two printed numbers before measuring speed.
On Linux x86-64, run `python3 -B tests/hooks/test_product_host.py target/debug/prpl` for the guarded comparison.
Each kernel reads the same bytes. Inaccessible pages on either side catch reads past the input.

### Compare the browser kernels

Run `python3 -B tests/hooks/test_product_lanes.py target/debug/prpl` with Zig, Node, Chromium and the checkout's browser dependencies.
It builds the program for standalone WebAssembly and checks two more builds with the same input.
One uses a scalar loop. The other uses `-msimd128` and `-DPRPL_ENABLE_PACKED_SIMD` to process 16 pairs at once.
The test prints paired times in nanoseconds, scalar first. It also checks the generated Arm instructions without running them.
These options affect compiled kernels. The playground uses a separate WebAssembly interpreter.

## GPU Multi-Kernel Compute (`@gpu`)

Compile every `@gpu` function in a file to SPIR-V, NVIDIA PTX, and WebGPU WGSL.

```bash
prpl build --backend gpu --gpu-format spirv examples/27_gpu_multi_kernel.prpl -o out/kernels.spv
prpl build --backend gpu --gpu-format ptx examples/27_gpu_multi_kernel.prpl -o out/kernels.ptx
prpl build --backend gpu --gpu-format wgsl examples/27_gpu_multi_kernel.prpl -o out/kernels.wgsl
```

## Real Embedded Microcontrollers (`--mcu`)

Use the [board exercises](gpu-and-embedded.md) to compare a calculation on your computer with a cross-compiled object.
Choose the processor first. The preset alone does not establish which pins or peripherals your board exposes.

| `--mcu` Preset | Silicon Family | Architecture & ABI |
| --- | --- | --- |
| `rp2040` | Raspberry Pi RP2040 | ARM Cortex-M0+ (`thumb-freestanding-eabi`) |
| `stm32f4` | STMicroelectronics STM32F4 | ARM Cortex-M4F (`thumb-freestanding-eabihf`) |
| `stm32h7` | STMicroelectronics STM32H7 | ARM Cortex-M7 (`thumb-freestanding-eabihf`) |
| `esp32c3` | Espressif ESP32-C3 | RISC-V RV32IMC (`riscv32-freestanding`) |
| `esp32c6` | Espressif ESP32-C6 | RISC-V RV32IMAC (`riscv32-freestanding`) |
| [`esp32c61`](mcu-esp32c61.md) | Espressif ESP32-C61 | RISC-V RV32IMAC (`riscv32-freestanding`) |
| `ch32v003` | WCH CH32V003 | RISC-V RV32EC (`riscv32-freestanding`) |
| `ch32v307` | WCH CH32V307 | RISC-V RV32IMACF (`riscv32-freestanding`) |

Build a freestanding object file. Inspect unresolved symbols with `nm -u out/rp2040.o` after the first command.

```bash
prpl build --mcu rp2040 examples/embedded_mcu/rp2040_pid_controller.prpl -o out/rp2040.o
prpl build --mcu stm32f4 examples/embedded_mcu/stm32f4_sensor_filter.prpl -o out/stm32f4.o
prpl build --mcu esp32c3 examples/embedded_mcu/esp32c3_telemetry_node.prpl -o out/esp32c3.o
prpl build --mcu ch32v003 examples/embedded_mcu/wch_ch32v_pwm_control.prpl -o out/ch32v003.o
```

Link the emitted `.o` file with your vendor startup code (`pico-sdk`, `STM32Cube`, `ESP-IDF`, or `ch32v003fun`).

Read-only Linux binaries need Landlock ABI 3 or later. They stop before running user code when enforcement fails.
