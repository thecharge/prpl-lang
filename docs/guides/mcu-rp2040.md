# RP2040 · Adjust a simulated motor

Each step uses the current error, accumulated error and change in error.
The simulated position reaches 510 after eight steps toward a target of 500.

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
cp boards/rp2040_pico.toml "$work/board.toml"
cp examples/embedded_mcu/rp2040_pid_controller.prpl "$work/main.prpl"
target/debug/prpl config --board "$work/board.toml" --json
target/debug/prpl run --vm "$work/main.prpl"
target/debug/prpl build --mcu rp2040 "$work/main.prpl" -o "$work/embedded.o"
size "$work/embedded.o"
target/debug/prpl build --mcu rp2040 --emit-c "$work/main.prpl" > "$work/program.c"
cc -O2 -ffreestanding -fno-builtin -I "$work" "$work/program.c" crates/prpl-cli/tests/support/embedded_builtin.c -lm -o "$work/host"
"$work/host"
```

Look for this output twice, once from the VM and once from the host executable.

```text
rp2040_measured=510 last_pwm=184
```

## Read the object sizes

| Section | Bytes | Contents |
| --- | ---: | --- |
| Text | 3911 | Code and read-only data |
| Data | 8 | Initialized writable data |
| BSS | 21914 | Storage cleared at startup |

These sizes describe the relocatable object. The final image also needs startup code, linking and a stack.
The [linked examples](gpu-and-embedded.md#run-the-cortex-m-examples-from-reset) check reset in a CPU emulator.
Physical reset and serial output remain unverified.

## Check the board assumptions

The `rp2040-pico` preset declares 270336 bytes of RAM and 2097152 bytes of flash.
These labels and logical pins come from the compiler report. Check your board revision before connecting anything.

| Port | Function | Signals in the board file |
| --- | --- | --- |
| `i2c0` | i2c | scl 5, sda 4 |
| `spi0` | spi | cs 17, miso 16, mosi 19, sck 18 |
| `uart0` | uart | rx 1, tx 0 |

## Follow the calculation

The source comes from `examples/embedded_mcu/rp2040_pid_controller.prpl`. Use the full checkout to resolve any imports.

```prpl local
// Bare-metal Raspberry Pi RP2040 (ARM Cortex-M0+) fixed-point PID motor controller.
// Zero heap, zero OS syscalls, 16 KB static fixed_slab.
fn clamp_i64(val: int, lo: int, hi: int): int {
    if val < lo {
        return lo
    }
    if val > hi {
        return hi
    }
    return val
}

fn pid_step(target: int, measured: int, integral: int, prev_err: int): int {
    let err = target - measured
    let p_term = err * 4
    let i_term = div(integral + err, 8)
    let d_term = (err - prev_err) * 2
    return clamp_i64(p_term + i_term + d_term, -1000, 1000)
}

fn main() {
    let mut measured = 0
    let mut integral = 0
    let mut prev_err = 0
    let mut last_pwm = 0
    for step in 0..8 {
        let pwm = pid_step(500, measured, integral, prev_err)
        let err = 500 - measured
        integral = integral + err
        prev_err = err
        measured = measured + div(pwm, 10)
        last_pwm = pwm
    }
    print(`rp2040_measured={measured} last_pwm={last_pwm}`)
}
```

Return to [GPU and embedded programming](gpu-and-embedded.md) for controller limits, drivers and bus examples.
