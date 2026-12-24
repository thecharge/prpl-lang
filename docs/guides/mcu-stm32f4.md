# STM32F4 · Limit a noisy reading

Clamp each sample to 0 through 255. Give the previous estimate three times the weight of the new sample.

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
cp boards/stm32f4_nucleo.toml "$work/board.toml"
cp examples/embedded_mcu/stm32f4_sensor_filter.prpl "$work/main.prpl"
target/debug/prpl config --board "$work/board.toml" --json
target/debug/prpl run --vm "$work/main.prpl"
target/debug/prpl build --mcu stm32f4 "$work/main.prpl" -o "$work/embedded.o"
size "$work/embedded.o"
target/debug/prpl build --mcu stm32f4 --emit-c "$work/main.prpl" > "$work/program.c"
cc -O2 -ffreestanding -fno-builtin -I "$work" "$work/program.c" crates/prpl-cli/tests/support/embedded_builtin.c -lm -o "$work/host"
"$work/host"
```

Look for this output twice, once from the VM and once from the host executable.

```text
stm32f4_filtered=153
```

## Read the object sizes

| Section | Bytes | Contents |
| --- | ---: | --- |
| Text | 29463 | Code and read-only data |
| Data | 0 | Initialized writable data |
| BSS | 38595 | Storage cleared at startup |

These sizes describe the relocatable object. The final image also needs startup code, linking and a stack.
The [linked examples](gpu-and-embedded.md#run-the-cortex-m-examples-from-reset) check reset in a CPU emulator.
Physical reset and serial output remain unverified.

## Check the board assumptions

The `stm32f4-nucleo-f446re` preset declares 131072 bytes of RAM and 524288 bytes of flash.
These labels and logical pins come from the compiler report. Check your board revision before connecting anything.

| Port | Function | Signals in the board file |
| --- | --- | --- |
| `i2c0` | i2c | scl 24, sda 25 |
| `spi0` | spi | cs 22, miso 20, mosi 21, sck 19 |
| `uart0` | uart | rx 3, tx 2 |

## Follow the calculation

The source comes from `examples/embedded_mcu/stm32f4_sensor_filter.prpl`. Use the full checkout to resolve any imports.

```prpl local
// Bare-metal STM32F4 (ARM Cortex-M4) fixed-point low-pass IMU sensor filter.
// Zero heap, zero OS syscalls, 32 KB static fixed_slab.
fn ema_update(prev_q8: int, sample_q8: int): int {
    let bounded = sample_q8.clamp(0, 255)
    return div(prev_q8 * 3 + bounded, 4)
}

fn main() {
    let samples = [100, 120, 140, 160, 180, 200]
    let mut filtered = 100
    for s in samples {
        filtered = ema_update(filtered, s)
    }
    print(`stm32f4_filtered={filtered}`)
}
```

Return to [GPU and embedded programming](gpu-and-embedded.md) for controller limits, drivers and bus examples.
