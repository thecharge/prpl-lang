---
name: prpl-embedded-mcu
description: Build freestanding PRPL firmware for ARM Cortex-M and RISC-V MCUs (including CH32V003) with slab bounds.
---

# PRPL Embedded and MCU Targets

PRPL compiles freestanding `no_std` firmware for ARM Thumb and RISC-V microcontrollers with deterministic slab memory.
Set `preferred = "slab"` and `spill_policy = "deny"` under `[memory]` in `pkg.toml`.

## Supported MCU Targets

- ARM Cortex-M: `prpl build --target thumb-freestanding-eabi --mcu <board> app.prpl -o fw.elf`.
- RISC-V 32-bit (incl. CH32V003): `prpl build --target riscv32-freestanding-none --mcu ch32v003 app.prpl -o fw.elf`.
- Inspect board peripheral declarations with `prpl config --board <file.toml>`.

```prpl
fn clamp_adc(raw: int, lo: int, hi: int): int {
    if raw < lo {
        return lo
    }
    if raw > hi {
        return hi
    }
    return raw
}

assert(clamp_adc(420, 0, 255) == 255, `bounded sensor clamp`)
```

## Rules

- ALWAYS prove register ranges with `prpl prove` before flashing.
- NEVER import `std/db`, `std/http`, or `std/os` in freestanding MCU firmware (zero-DB symbol discipline).
