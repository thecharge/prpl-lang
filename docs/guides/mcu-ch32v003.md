# CH32V003 · Calculate a duty cycle

Step five of ten gives 500 thousandths. Sum all eleven steps from zero to ten.

**Physical board results unavailable.** The output below comes from the VM and a host executable.
The object sizes describe compiled code. Serial readings and pin timings need a board run.

## Run the calculation

Use Linux with Rust, Zig 0.14.0, a C compiler and GNU binutils.
Run the commands from the PRPL checkout. The VM runs the source first.
The compiler then builds a target object and emits the same program in C.
The final two commands compile and run that C on your computer.

```bash
cargo build --locked -p prpl-cli
work="$(mktemp -d)"
cp boards/ch32v003_evt.toml "$work/board.toml"
cp examples/embedded_mcu/wch_ch32v_pwm_control.prpl "$work/main.prpl"
target/debug/prpl config --board "$work/board.toml" --json
target/debug/prpl run --vm "$work/main.prpl"
target/debug/prpl build --mcu ch32v003 "$work/main.prpl" -o "$work/embedded.o"
size "$work/embedded.o"
target/debug/prpl build --mcu ch32v003 --emit-c "$work/main.prpl" > "$work/program.c"
cc -O2 -ffreestanding -fno-builtin -I "$work" "$work/program.c" crates/prpl-cli/tests/support/embedded_builtin.c -lm -o "$work/host"
"$work/host"
```

Look for this output twice, once from the VM and once from the host executable.

```text
wch_ch32v_duty_sum=5500
```

## Read the object sizes

| Section | Bytes | Contents |
| --- | ---: | --- |
| Text | 2724 | Code and read-only data |
| Data | 8 | Initialized writable data |
| BSS | 1228 | Storage cleared at startup |

These sizes describe the relocatable object. The final image also needs startup code, linking and a stack.
The [linked PWM walkthrough](gpu-and-embedded.md#fit-a-pwm-calculation-in-2-kib) also checks reset in a CPU emulator.
Physical reset and pin output remain unverified.

## Check the board assumptions

The `ch32v003-evt` preset declares 2048 bytes of RAM and 16384 bytes of flash.
These labels and logical pins come from the compiler report. Check your board revision before connecting anything.

| Port | Function | Signals in the board file |
| --- | --- | --- |
| `i2c0` | i2c | scl 12, sda 11 |
| `uart0` | uart | rx 6, tx 5 |

## Follow the calculation

The source comes from `examples/embedded_mcu/wch_ch32v_pwm_control.prpl`. Use the full checkout to resolve any imports.

```prpl local
// Bare-metal WCH CH32V003 / CH32V307 (RISC-V32) bounded PWM duty ramp controller.
// Zero heap, zero OS syscalls, deterministic fixed_slab execution.
fn duty_cycle_permille(step: int, total_steps: int): int {
    if total_steps <= 0 || step <= 0 {
        return 0
    }
    if step >= total_steps {
        return 1000
    }
    return div(step * 1000, total_steps)
}

fn main() {
    let mut sum = 0
    for s in 0..11 {
        sum = sum + duty_cycle_permille(s, 10)
    }
    print(`wch_ch32v_duty_sum={sum}`)
}
```

Return to [GPU and embedded programming](gpu-and-embedded.md) for controller limits, drivers and bus examples.
