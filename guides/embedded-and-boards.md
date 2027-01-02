# Embedded Microcontrollers and Board Definitions Guide

PRPL compiles typed programs to freestanding ARM Cortex-M and RISC-V microcontrollers with zero garbage collection.
Use one codebase for host simulation, QEMU parity checks, stack budget proofs, and bare-metal flashing.

## Supported MCU presets

| Preset | Architecture | Flash | RAM | Typical peripherals |
| :--- | :--- | :---: | :---: | :--- |
| `ch32v003` | RV32EC | 16 KiB | 2 KiB | GPIO, TIM, UART, I2C, SPI |
| `ch32v307` | RV32IMACF | 256 KiB | 64 KiB | Ethernet, USB OTG, CAN, DMA |
| `esp32c3` | RV32IMC | 4 MiB | 400 KiB | Wi-Fi, BLE, USB Serial/JTAG |
| `esp32c6` | RV32IMAC | 4 MiB | 512 KiB | Wi-Fi 6, BLE 5, Thread/Zigbee |
| `esp32c61` | RV32IMAC | 4 MiB | 320 KiB | Wi-Fi 6, BLE 5, static slab |
| `nrf52840` | Cortex-M4F | 1 MiB | 256 KiB | BLE 5, Thread/Zigbee, USB, SAADC |
| `rp2040` | Cortex-M0+ | 2 MiB | 264 KiB | Dual-core, PIO, USB, DMA |
| `rp2350` | Cortex-M33 | 4 MiB | 520 KiB | Dual-core, PIO, FPU, USB, DMA |
| `stm32f4` | Cortex-M4F | 1 MiB | 192 KiB | FPU, CAN, USB OTG, SPI, DMA |
| `stm32h7` | Cortex-M7 | 2 MiB | 1 MiB | Dual-issue, CAN FD, Ethernet, DMA |

See individual board notes in `docs/guides/mcu-*.md` and [Chapter 14: Bare-Metal Embedded MCUs](../language/14-embedded-mcus.md).

## Pluggable `boards/*.toml` definitions

PRPL separates board wiring from application code using declarative board manifests.
Inspect any board definition directly from the CLI before compiling:

```bash
prpl config --board boards/stm32f4_nucleo.toml
prpl config --board boards/raspberrypi/rp2040.toml
prpl config --board boards/raspberrypi/rp2350.toml
prpl config --board boards/nordic/nrf52840.toml
prpl config --board boards/esp32c6_devkitc1.toml
prpl config --json --board boards/ch32v003_evt.toml
```

A custom board manifest declares MCU, architecture, clock speed, flash/RAM limits, `stack_bytes`, pins, and named ports:

```toml
[board]
name = "my_sensor_node"
mcu = "stm32f4"
arch = "arm-cortex-m"
clock_hz = 180_000_000
flash_bytes = 524_288
ram_bytes = 131_072
stack_bytes = 4096

[pins]
led = { pin = 5, mode = "output", active_low = false, description = "Status LED" }

[ports.uart0]
kind = "uart"
tx = 2
rx = 3
baud = 115_200
description = "Primary UART console"
```

Declare your target constraints in `pkg.toml` so the compiler checks RAM and capabilities on every build:

```toml
[package]
name = "motor_ctrl"
version = "0.1.0"
level = 3

[memory]
preferred = "slab"
supported = ["slab", "fixed_slab"]
spill_policy = "deny"

[capabilities]
fs = "none"
net = false
exec = false
```

## Vendor registers with CMSIS-SVD

Import chip-vendor CMSIS-SVD XML files to map peripheral base addresses and bitfield masks without manual typos.
Keep generated register constants in a dedicated board header and validate pin maps with `prpl config --board`.
Never scatter raw magic addresses inside control loops.

## Volatile MMIO, DMA alignment, and wire codecs

Bare-metal C11 output uses volatile memory-mapped I/O helpers (`embedded_mmio.h`) and fixed-size DMA rings (`prpl_dma_ring_t`).
Size DMA buffers and static pools deterministically using [`std/ram`](../std/ram.md):

- `ram.align_up(size, align)` aligns buffers to 4-byte or 32-byte cache lines.
- `ram.pool_layout(block_size, count, align)` computes total slab bytes and stride.
- `ram.dma_checksum(payload_hex)` checks DMA transfer integrity before processing frames.

Pair `std/ram` with freestanding-compatible codecs: [`std/bits`](../std/bits.md), [`std/hid`](../std/hid.md), [`std/usb`](../std/usb.md), [`std/sdio`](../std/sdio.md), [`std/ble`](../std/ble.md), and [`std/wifi`](../std/wifi.md).

## End-to-end bounded controller example

Test exact fixed-point control math and DMA framing on the host VM before touching hardware:

```prpl
use `std/mem`
use `std/ram`
use `std/bits`

fn clamp_pwm(value: int): int {
    if value < 0 { return 0 }
    if value > 1000 { return 1000 }
    return value
}

fn pid_step(target: int, measured: int, prev_err: int): int {
    let err = target - measured
    let raw = (err * 4) + (err - prev_err)
    return clamp_pwm(raw)
}

@unit
test `bounded motor controller matches slab and DMA budgets` {
    let dma_bytes = ram.align_up(250, 32) or exit `align failed`
    let status_mask = bits.or(bits.shl(1, 0), bits.shl(1, 3))
    let duty = mem.limit(16<KB>) {
        return pid_step(500, 420, 60)
    } or exit `arena budget exceeded`

    assert(dma_bytes == 256, `DMA buffer aligns to 32-byte cache line`)
    assert(status_mask == 9, `sets enable and ready bits`)
    assert(duty == 340, `PID output stays inside 0..1000 PWM range`)
    print(`dma={dma_bytes} mask={status_mask} duty={duty}`)
}
```

Run tests on the host first:

```bash
prpl check --level 3 motor_ctrl.prpl
prpl test --vm --level 3 motor_ctrl.prpl
```

## Static stack budgets, `@stack_bytes(N)`, WCET, and `chip-assurance.json`

Freestanding builds forbid unbounded recursion and dynamic heap growth.
The C11 embedded backend measures worst-case call-graph stack frames using GCC or Clang `-fstack-usage` (`.su`) output.
It aligns every frame to the target ABI boundary and checks the sum against `stack_bytes`.

Every freestanding `extern fn` must declare an explicit `@stack_bytes(N)` annotation.
The compiler merges those bounds with cross-TU `.su` records and fails closed if any `extern fn` omits `@stack_bytes(N)`.

```prpl
@stack_bytes(64)
extern fn hal_uart_write_byte(byte: int): int
```

Record formal bounds alongside stack checks using Z3 `prove` blocks:

```prpl
prove `clamp_pwm stays inside hardware timer range` {
    let x: int = any()
    let y = clamp_pwm(x)
    assert(y >= 0 && y <= 1000)
}
```

Run `prpl prove motor_ctrl.prpl` to discharge integer range proofs mathematically before flashing.
Release and CI builds emit `chip-assurance.json` receipts capturing target arch, stack bytes, and proof pass status.

## Cross-compiling and QEMU parity checks

Compile freestanding object files directly with `--mcu`:

```bash
prpl build --mcu stm32f4 --optimize motor_ctrl.prpl -o motor_stm32f4.o
prpl build --mcu rp2040 --optimize motor_ctrl.prpl -o motor_rp2040.o
prpl build --mcu rp2350 --optimize motor_ctrl.prpl -o motor_rp2350.o
prpl build --mcu nrf52840 --optimize motor_ctrl.prpl -o motor_nrf52840.o
prpl build --mcu esp32c6 --optimize motor_ctrl.prpl -o motor_esp32c6.o
prpl build --mcu ch32v003 --optimize motor_ctrl.prpl -o motor_ch32v003.o
```

Run the automated QEMU system-mode verification suite to emit `chip-assurance.json`:

```bash
bash scripts/verify_embedded_qemu.sh
```

Check bit-for-bit parity between host native execution and QEMU user-mode emulation:

```bash
prpl build --optimize motor_ctrl.prpl -o motor_host
./motor_host > host.out
qemu-arm ./motor_arm_elf > qemu.out
diff -u host.out qemu.out
```

Zero diff confirms identical integer arithmetic, checksums, and state transitions across host and target ISAs.

## Flashing real hardware

Link the compiled `.o` file with your board startup script and flash with standard open-source tools:

| Family | Flash tool | Example command |
| :--- | :--- | :--- |
| ARM Cortex-M (`stm32f4`, `stm32h7`, `rp2040`, `rp2350`, `nrf52840`) | `probe-rs` | `probe-rs run --chip STM32F407VGTx firmware.elf` |
| ARM Cortex-M (SWD/JTAG) | `openocd` | `openocd -f interface/stlink.cfg -f target/stm32f4x.cfg -c "program firmware.elf verify reset exit"` |
| Espressif RISC-V (`esp32c3`, `esp32c6`) | `esptool.py` | `esptool.py --chip esp32c6 write_flash 0x0 firmware.bin` |
| WCH RISC-V (`ch32v003`, `ch32v307`) | `wlink` | `wlink flash firmware.bin` |

## Troubleshooting

- **Stack overflow rejected at build time:** Lower local array sizes or increase `stack_bytes` after auditing ISR depth.
- **Missing `@stack_bytes(N)` on `extern fn`:** Measure the C helper with `-fstack-usage` and annotate its exact bound.
- **Unsupported `std/*` module error:** Check the `Embedded` column in the [Standard Library Index](../std/index.md).
- **Unexpected RAM growth:** Set `preferred = "slab"` and `spill_policy = "deny"` in `pkg.toml`. Wrap hot paths in `mem.limit(...)`.
