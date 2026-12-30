# Chapter 14: Bare-Metal Embedded MCUs and Static Arenas
Compile typed PRPL code to bare-metal microcontrollers with zero GC and fixed RAM budgets.
## Supported Board Presets
| Family | Targets | Highlights |
| :--- | :--- | :--- |
| Espressif RISC-V | `esp32c3`, `esp32c6`, `esp32c61` | Static slab, UART, CAN, USB Serial/JTAG |
| WCH RISC-V | `ch32v003`, `ch32v307` | Fits in 2 KiB RAM and 16 KiB flash |
| ARM Cortex-M | `stm32f4`, `stm32h7`, `rp2040` | CAN FD, USB device/host, DMA-ready buffers |
Bound controller loops inside `mem.limit(...)`, align DMA slabs with `std/ram`, and build via `prpl build --mcu stm32f4 main.prpl -o main.o`.
Read the full [Embedded and Boards Guide](../guides/embedded-and-boards.md) for `boards/*.toml`, QEMU, and WCET proofs.
## Exercise
Compute `ram.align_up(100, 32)` and assert that it returns `128`.

```prpl
use `std/mem`

use `std/ram`

fn clamp_unit(x: int): int {
    if x < 0 { return 0 }
    if x > 100 { return 100 }
    return x
}

fn book_pwm_duty(step: int, total_steps: int): int { return div(step * 1000, total_steps) }

fn book_pid_step(target: int, measured: int, prev_err: int): int { return clamp_unit(((target - measured) * 3) + ((target - measured) - prev_err)) }

test `Embedded PWM Ramp in Bounded Arena` {
    let aligned_dma = ram.align_up(500, 32) or exit `align failed`
    let checksum = ram.dma_checksum(`0a141e28`) or exit `checksum failed`
    let result = mem.limit(64<KB>) {
        @allow_mutation(`accumulate 11-step PWM duty ramp`)
        let mut total = 0
        for step in 0..=10 { total += book_pwm_duty(step, 10) }
        return { duty_sum: total, pid_out: book_pid_step(80, 60, 15) }
    } or exit `embedded arena limit exceeded`
    assert(aligned_dma == 512 && checksum > 0 && result.duty_sum == 5500 && result.pid_out == 65, `DMA, PWM ramp, and PID clamp`)
    print(`mcu_pwm_sum={result.duty_sum} pid={result.pid_out} dma_bytes={aligned_dma}`)
}
```

Output:

```text
mcu_pwm_sum=5500 pid=65 dma_bytes=512
```

Verified test: `Embedded PWM Ramp in Bounded Arena` (`e80cdcfa41ab`).
