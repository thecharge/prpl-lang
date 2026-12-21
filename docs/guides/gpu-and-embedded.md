# GPU Kernels and Embedded MCU Boards

PRPL compiles one language to host CPUs, GPU compute kernels, and freestanding microcontrollers (MCUs).

## 1. Freestanding Embedded MCU Targets

PRPL builds built-in silicon support for seven MCU families with zero libc heap or POSIX dependencies:

| MCU Preset | Architecture | Typical Target | Memory Engine |
| :--- | :--- | :--- | :--- |
| `esp32c3` | `riscv32` | ESP32-C3 | `fixed_slab` |
| `esp32c6` | `riscv32` | ESP32-C6 | `fixed_slab` |
| `ch32v003` | `riscv32` | WCH CH32V003 | `fixed_slab` |
| `ch32v307` | `riscv32` | WCH CH32V307 | `fixed_slab` |
| `stm32f4` | `arm-cortex-m` | STM32F4 series | `fixed_slab` |
| `stm32h7` | `arm-cortex-m` | STM32H7 series | `fixed_slab` |
| `rp2040` | `arm-cortex-m` | Raspberry Pi Pico | `fixed_slab` |

## 2. External Board Definition TOML (`boards/*.toml`)

Physical pinouts never belong hardcoded inside the compiler.
Define your board's pins and ports in an external TOML file (for example `boards/esp32c3-devkitm-1.toml`):

```toml
[board]
name = "esp32c3-devkitm-1"
mcu = "esp32c3"
arch = "riscv32"
clock_hz = 160000000
ram_bytes = 409600
flash_bytes = 4194304

[pins.led]
pin = 8
mode = "output"
active_low = true
description = "Onboard status LED"

[ports.uart0]
kind = "uart"
tx = 21
rx = 20
baud = 115200
```

Select the board in `pkg.toml`:

```toml
[build]
board = "boards/esp32c3-devkitm-1.toml"

[memory]
backend = "fixed_slab"
spill = "forbid"
```

### Automatic Validation and LSP Support

- **Pin conflict detection:** PRPL rejects duplicate GPIO pin claims across `[pins]` and `[ports]` before compilation.
- **LSP hover and completion:** Hovering `board.led` or `board.uart0` shows the physical GPIO pin, polarity, baud rate, and board RAM size.

## 3. GPU Compute Kernels (`@gpu`)

Mark pure numeric kernels with `@gpu` for parallel dispatch:

```prpl
@gpu
fn scale_add(a: float, x: float, y: float): float {
    return a * x + y
}
```

Compile and verify GPU lowering:

```bash
prpl build --backend gpu kernel.prpl -o kernel.wgsl
```

- Pure integer and floating-point arithmetic lowers cleanly to WGSL/SPIR-V kernels.
- Side effects (file I/O, network, dynamic allocation) inside `@gpu` are rejected at compile time.
- When no hardware GPU is present, tests verify exact parity against the CPU oracle.
