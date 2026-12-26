# Chapter 14: Bare-Metal Embedded MCUs and Static Arenas
Compile the same typed PRPL code to bare-metal microcontrollers with zero garbage collection and fixed RAM budgets.

## Supported Board Presets

| Family | Targets | Highlights |
| :--- | :--- | :--- |
| Espressif RISC-V | `esp32c3`, `esp32c6`, `esp32c61` | Static slab, UART, CAN, USB Serial/JTAG |
| WCH RISC-V | `ch32v003`, `ch32v307` | Fits in 2 KiB RAM and 16 KiB flash |
| ARM Cortex-M | `stm32f4`, `stm32h7`, `rp2040` | CAN FD, USB device/host, DMA-ready buffers |

## Step-by-Step: Bound RAM for a Microcontroller
1. Wrap controller logic in `mem.limit(...)` to forbid unbounded heap growth.
2. Test the exact integer math in the VM or host binary first.
3. Build a board object with `prpl build --mcu stm32f4 main.prpl -o main.o`.

```prpl
use `std/mem`

fn book_pwm_duty(step: int, total_steps: int): int {
    return div(step * 1000, total_steps)
}

test `Embedded PWM Ramp in Bounded Arena` {
    let duty_sum = mem.limit(64<KB>) {
        @allow_mutation(`accumulate 11-step PWM duty ramp`)
        let mut total = 0
        for step in 0..=10 {
            total += book_pwm_duty(step, 10)
        }
        return total
    } or exit `embedded arena limit exceeded`
    assert(duty_sum == 5500, `11-step ramp sums to 5500`)
    print(`mcu_pwm_sum={duty_sum}`)
}
```

Output:

```text
mcu_pwm_sum=5500
```

Verified test: `Embedded PWM Ramp in Bounded Arena` (`884479a48262`).
