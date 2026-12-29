# PRPL Production Embedded Ecosystem and Chip-Assurance Vision

PRPL compiles safe, zero-heap programs for bare-metal microcontrollers.
This document defines the production embedded standard library, silicon matrix, and verification architecture.
It also specifies the hypergraph chip-assurance certificate emitted on every microcontroller build.

## 1. Out-of-the-Box Embedded Standard Library

Embedded developers often choose between easy scripting tools and safe low-level languages.
PRPL delivers readable syntax with zero-heap native C11 execution and compile-time hardware checks.

### 1.1 Ecosystem Comparison

PRPL combines high-level ergonomics with static proof guarantees missing from existing embedded stacks.

| Platform | Runtime Model | Memory Safety | Pin and MMIO Checks | Proof Certificate |
| :--- | :--- | :--- | :--- | :--- |
| `Arduino` Core | Native C++ | Manual heap and stack | Runtime pin numbers | None |
| `MicroPython` `machine` | Bytecode VM | Garbage collected heap | Runtime exceptions | None |
| `CircuitPython` `busio` | Bytecode VM | Garbage collected heap | Runtime exceptions | None |
| Rust `embedded-hal` v1.0 | Native `no_std` | Borrow checker | Type-state generics | None |
| `Zephyr` RTOS | Native C | Manual C buffers | `Devicetree` macros | None |
| Vendor `HAL` SDKs (`STM32Cube`, `ESP-IDF`, `Pico SDK`, `WCH`) | Native C | Manual C pointers | Header constants | None |
| PRPL Embedded | Native freestanding C11 | Static `FixedSlab` arena | Compile-time SVD and `board.toml` | `PROVED` + `TESTED` ledger |

### 1.2 Standard Library Module Map

Every embedded module compiles to zero-allocation C11 calls in `crates/prpl-backend-c11/c_src/`.
No module may import `malloc`, `free`, `socket`, or hosted POSIX symbols.

| Module | Hardware Scope | Compile-Time Guarantees |
| :--- | :--- | :--- |
| `std/gpio` | Digital input, output, pull resistors, active-low polarity, edge interrupts | Validated against `[pins]` in `board.toml` |
| `std/pwm` | Duty cycle, frequency, timer channels, complementary dead-time | Timer channel and pin routing checked |
| `std/adc` | Single-sample and DMA-backed analog reads with fixed-point scaling | Channel range and bit width verified |
| `std/i2c` | Controller and target bus transfers with 7-bit or 10-bit addresses | Pull-up mode and bounded timeout required |
| `std/spi` | Full-duplex synchronous transfers, clock modes, DMA ring buffers | Bus pins and buffer length verified |
| `std/uart` | Hardware serial framing, baud calculation, `RS-485` enable, DMA rings | Baud error bounds and ring alignment checked |
| `std/can` | Classical `CAN 2.0` and `CAN FD` frames, filters, bounded queues | Bitrate and queue capacity verified |
| `std/watchdog` | Independent hardware watchdog with refresh windows | Refresh path checked against max interval |
| `std/rtc` | Calendar clock, wake alarms, low-power sleep domains | Clock source and alarm bounds verified |
| `std/flash` | Non-volatile sector erase and aligned page programming | Sector alignment and protected boot ranges enforced |
| `std/neopixel` | Cycle-accurate `WS2812` and `SK6812` output via `PIO`, `RMT`, or `SPI` | Exact timing budget and LED count bounded |
| `std/ble` | `BLE` advertising, `GATT` services, bounded packet rings | Requires `[capabilities] ble = true` and radio MCU |
| `std/wifi` | Station and access-point links with bounded TLS buffers | Requires `[capabilities] wifi = true` and radio MCU |

Radio modules (`std/ble` and `std/wifi`) fail closed at compile time on non-radio chips.
Existing `runtime/embedded/` drivers (`uart.prpl`, `can.prpl`, `bus.prpl`, `analog.prpl`) serve as the foundation for these modules.

### 1.3 Maximum Safe Embedded Language Subset

PRPL keeps the richest safe language subset working on bare-metal hardware.
Cross-compilation via `zig cc`, `lld`, and vendor toolchains targets every MCU architecture from Linux, macOS, and Windows hosts.

- **Types and flow:** Typed records, tagged unions, pattern matching, and `|>` pipe chains compile to flat C11 code.
- **Memory safety:** `mem.limit` scoped budgets and deterministic `FixedSlab` arenas replace dynamic heap allocation completely.
- **Pure utility modules:** Scalar `std/math`, `std/bits`, `std/bytes`, and `std/path` work identically on host and MCU targets.
- **Hardware I/O:** `std/gpio`, `std/i2c`, `std/spi`, `std/uart`, `std/pwm`, `std/adc`, and `std/can` bind directly to board definitions.
- **Zero-cost safety:** Bounds checks, overflow guards, and capability gates stay active without garbage collection or OS threads.

## 2. Production Vendor and Architecture Matrix

PRPL currently ships eight built-in presets in `crates/prpl-config/src/board.rs`.
These cover `esp32c3`, `esp32c6`, `esp32c61`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`, and `ch32v307`.
Beta expands this registry into a complete production matrix across three architecture families.

### 2.1 ARM Cortex-M Targets

| Vendor | Silicon Families | Core Architectures | Toolchain and Flasher |
| :--- | :--- | :--- | :--- |
| `STMicroelectronics` | `STM32` `F0`, `F1`, `F4`, `G4`, `H7`, `U5` | `Cortex-M0`, `M3`, `M4F`, `M7`, `M33` | `zig cc`, `probe-rs` |
| `Raspberry Pi` | `RP2040`, `RP2350` | `Cortex-M0+`, `Cortex-M33` + `Hazard3` `RV32IMAC` | `zig cc`, `picotool`, `probe-rs` |
| `Nordic` | `nRF52840`, `nRF5340`, `nRF54L` | `Cortex-M4F`, `Cortex-M33` | `zig cc`, `probe-rs` |
| `Renesas` | `RA4M1` (`Arduino Uno R4`) | `Cortex-M4F` | `zig cc`, `probe-rs`, `bossac` |
| `Microchip` | `SAMD21`, `SAMD51` | `Cortex-M0+`, `Cortex-M4F` | `zig cc`, `probe-rs`, `uf2` |
| `NXP` | `i.MX RT` (`RT1010`, `RT1060`, `RT1170`) | `Cortex-M7` | `zig cc`, `probe-rs` |

### 2.2 RISC-V Targets

| Vendor | Silicon Families | Core Architectures | Toolchain and Flasher |
| :--- | :--- | :--- | :--- |
| `WCH` | `CH32V003`, `CH32V203`, `CH32V307` | `RV32EC`, `RV32IMAC`, `RV32IMAFC` | `zig cc`, `wlink` |
| `Espressif` | `ESP32-C3`, `ESP32-C6`, `ESP32-C61`, `ESP32-P4` | `RV32IMC`, `RV32IMAC`, `RV32IMAFC` | `zig cc`, `espflash` |
| `GigaDevice` | `GD32VF103` | `RV32IMAC` (`Bumblebee`) | `zig cc`, `probe-rs`, `dfu-util` |

### 2.3 Xtensa and AVR Targets

| Vendor | Silicon Families | Core Architectures | Toolchain and Flasher |
| :--- | :--- | :--- | :--- |
| `Espressif` | `ESP32`, `ESP32-S3` | `Xtensa LX6`, `Xtensa LX7` | `esp-clang` or `xtensa-esp-elf-gcc`, `espflash` |
| `Microchip` | `ATmega328P` (`Arduino Uno` and `Nano`) | `AVR` 8-bit | `avr-gcc` or `clang --target=avr`, `avrdude` |

Each silicon target defines exact memory regions, vector tables, linker scripts, and startup stubs.
Dual-architecture chips like `RP2350` let users select `--arch cortex-m33` or `--arch hazard3-rv32`.

### 2.4 Declarative User-Modifiable Board Definitions

Developers can add or edit any board under `boards/<vendor>/<chip>.toml` without recompiling the PRPL compiler.
Use `prpl config --board <file.toml>` to validate and select a board, then run `prpl build --board <file.toml>`.

```toml
[board]
name = "stm32f401re-nucleo"
vendor = "st"
mcu = "stm32f401re"
family = "stm32f4"
clock_hz = 84_000_000
capabilities = ["gpio", "uart", "spi", "i2c", "pwm", "adc", "dma"]

[memory]
flash_origin = 0x0800_0000
flash_bytes = 524_288
ram_origin = 0x2000_0000
ram_bytes = 98_304
stack_bytes = 8_192
slab_bytes = 32_768

[isa]
triple = "thumbv7em-none-eabihf"
cpu = "cortex-m4"
fpu = "fpv4-sp-d16"
abi = "eabihf"
endian = "little"

[svd]
path = "svd/st/STM32F401.svd"
sha256 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"

[mmio]
ranges = [
  { name = "periph", start = 0x4000_0000, end = 0x5FFF_FFFF },
  { name = "ppb", start = 0xE000_0000, end = 0xE00F_FFFF },
]

[pins]
led = { pin = 5, mode = "output", active_low = false, description = "User green LED (PA5)" }
button = { pin = 13, mode = "input_pullup", active_low = true, description = "Blue button (PC13)" }

[peripherals.uart0]
kind = "uart"
tx = 2
rx = 3
baud = 115_200
dma_tx = 6
irq = 38

[peripherals.spi0]
kind = "spi"
sck = 5
mosi = 7
miso = 6
cs = 4
dma_rx = 0
dma_tx = 3
irq = 35

[peripherals.i2c0]
kind = "i2c"
sda = 9
scl = 8
irq = 31

[peripherals.pwm0]
kind = "pwm"
pin = 0
irq = 28

[peripherals.adc0]
kind = "adc"
pin = 1
dma_rx = 0
irq = 18

[peripherals.can0]
kind = "can"
tx = 12
rx = 11
bitrate = 500_000
irq = 20

[linker]
template = "boards/linker/cortex_m_generic.ld.tmpl"
entry = "Reset_Handler"
vector_table_offset = 0x0000_0000
```

The compiler reads `[memory]`, `[isa]`, `[mmio]`, `[pins]`, `[peripherals]`, and `[linker]` dynamically at build time.
Invalid pin numbers, illegal MMIO addresses, or unknown IRQ vectors fail immediately during `prpl config --board`.

## 3. Simulation, Validation, and Chip-Assurance Certificate

Embedded teams need strong assurance that firmware will not brick a board or overflow memory.
PRPL turns "guaranteed to run on Chip X" into a machine-verifiable build artifact.

### 3.1 CMSIS-SVD Ingestion

Vendor `CMSIS-SVD` XML files describe every peripheral register on a chip.
PRPL adds a deterministic importer (`prpl board import-svd <file.svd>`) that generates two artifacts:

- Typed board definitions under `boards/<vendor>/<chip>.toml` with flash, RAM, stack, and IRQ limits.
- Register and bit field nodes (`board:<vendor>:<chip>`) inside the compiler hypergraph.

At compile time, `prpl-check` verifies every MMIO base address, offset, alignment, bit field mask, and access mode.
Writing to a read-only register or an unmapped address fails the build immediately.

### 3.2 Multi-Tier Simulation and Formal Verification

PRPL verifies firmware across three distinct assurance tiers before hardware deployment.

| Tier | Verification Tools | Coverage Scope | Evidence Label |
| :--- | :--- | :--- | :--- |
| Tier 1: Formal | `Z3` SMT, `zig cc -fstack-usage`, `CBMC` | Arithmetic bounds, WCET stack depth, DMA rings, MMIO safety | `PROVED` |
| Tier 2: Simulation | `Renode`, `QEMU`, `Unicorn`, `Wokwi` CI | Reset vector, peripheral registers, UART/SPI/I2C, LED timing | `TESTED` |
| Tier 3: Hardware | `scripts/hil_mcu_verify.sh` (`probe-rs`, `espflash`, `picotool`, `wlink`) | Real silicon boot, clock jitter, physical UART/RTT checksum | `TESTED` (`HIL`) |

- `Renode` simulates full-board peripherals for `STM32`, `nRF52`, and `RISC-V` targets.
- `QEMU` system mode validates `mps2-an386`, `lm3s6965evb`, `esp32c3`, and `virt` bare-metal images.
- `Unicorn` executes `CH32V003` `RV32EC` instruction streams where `QEMU` lacks board models.
- `Wokwi` CI runs headless circuit tests for interactive pins, displays, and `NeoPixel` strips.
- `CBMC` proves zero out-of-bounds DMA writes and lock-free ring invariants in `formal/cbmc/`.
- `embedded_stack.rs` combines `Z3` bounds with `.su` frame sizes to prove worst-case stack usage across IRQs.

### 3.3 Hypergraph and PCO Integration

PRPL models target hardware constraints inside its `UUIDv7` hypergraph (`crates/prpl-query/src/graph.rs`).
Target facets link source functions to hardware nodes (`board:<vendor>:<chip>`, `mmio:<periph>:<reg>`, `irq:<n>`).
The proof-carrying ledger (`crates/prpl-opt/src/pco.rs`) records every static check and test receipt.

Every `prpl build --mcu <chip>` invocation emits a signed JSON **Chip-Assurance Certificate** (`chip-assurance.json`).

- `PROVED` entries certify flash size, SRAM slab bounds, WCET stack depth, zero hosted symbols, and SVD MMIO validity.
- `TESTED` entries attach `Renode`, `QEMU`, `Unicorn`, `Wokwi`, or HIL logs bound to the firmware SHA-256.
- The ledger is strictly fail-closed: `TESTED` or `BOUNDED` evidence never upgrades to `PROVED`.

A dedicated section in `docs/research/hypergraph-vectors/` will formalize this model.
It will define hardware-constraint hypergraph facets for both MCU and GPU targets alongside `PcoLedger` soundness proofs.

### 3.4 Automated Skills and Live Documentation

Maintaining manual documentation for many chips causes drift.
PRPL generates documentation, guides, and agent skills directly from the `boards/**/*.toml` registry and `prpl config --board`.

- `prpl doc --readme` regenerates the live board support matrix and board-authoring guide from verified `boards/**/*.toml` files.
- `prpl doc --readme` also emits compact (`<= 500`-token) per-MCU-family skill files under `docs/skills/prpl-mcu-<family>/SKILL.md`.
- Each generated skill lists pin rules, memory budgets, `prpl config --board` usage, supported stdlib modules, and exact flash commands.

## 4. Verification and Delivery Plan

All embedded ecosystem milestones are tracked as atomic Beta tasks in `openspec/changes/deliver-prpl-beta/tasks.md`.

- Tasks `A5-509` through `A5-511` deliver `CMSIS-SVD` ingestion and the full freestanding embedded standard library.
- Tasks `A5-512` through `A5-513` expand the ARM Cortex-M, RISC-V, Xtensa, and AVR silicon registry.
- Tasks `A5-514` through `A5-516` deliver multi-tier simulation, hypergraph chip-assurance certificates, the paper section, and automated skills.
- Every task requires positive, negative, and recovery verification against a real candidate binary.
