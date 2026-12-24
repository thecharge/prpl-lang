# STM32H7 · Smooth three consecutive readings

Start with two copies of 120. Give the middle reading double weight and divide by four.
The program adds all six filtered results.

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
cp boards/stm32h7_nucleo.toml "$work/board.toml"
cp examples/embedded_mcu/stm32h7_filter.prpl "$work/main.prpl"
target/debug/prpl config --board "$work/board.toml" --json
target/debug/prpl run --vm "$work/main.prpl"
target/debug/prpl build --mcu stm32h7 "$work/main.prpl" -o "$work/embedded.o"
size "$work/embedded.o"
target/debug/prpl build --mcu stm32h7 --emit-c "$work/main.prpl" > "$work/program.c"
cc -O2 -ffreestanding -fno-builtin -I "$work" "$work/program.c" crates/prpl-cli/tests/support/embedded_builtin.c -lm -o "$work/host"
"$work/host"
```

Look for this output twice, once from the VM and once from the host executable.

```text
stm32h7_sum=797
```

## Read the object sizes

| Section | Bytes | Contents |
| --- | ---: | --- |
| Text | 30988 | Code and read-only data |
| Data | 0 | Initialized writable data |
| BSS | 71363 | Storage cleared at startup |

These sizes describe the relocatable object. The final image also needs startup code, linking and a stack.
The [linked examples](gpu-and-embedded.md#run-the-cortex-m-examples-from-reset) check reset in a CPU emulator.
Physical reset and serial output remain unverified.

## Check the board assumptions

The `stm32h7-nucleo-h743zi` preset declares 1048576 bytes of RAM and 2097152 bytes of flash.
These labels and logical pins come from the compiler report. Check your board revision before connecting anything.

| Port | Function | Signals in the board file |
| --- | --- | --- |
| `i2c0` | i2c | scl 24, sda 25 |
| `spi0` | spi | cs 4, miso 6, mosi 7, sck 5 |
| `uart0` | uart | rx 57, tx 56 |

## Follow the calculation

The source comes from `examples/embedded_mcu/stm32h7_filter.prpl`. Use the full checkout to resolve any imports.

```prpl local
// Smooth integer sensor readings with a three-tap filter. Repeat the first sample at startup.
fn main() {
    let mut first = 120
    let mut second = 120
    let mut checksum = 0
    for sample in [120, 124, 132, 160, 148, 120] {
        let filtered = div(first + 2 * second + sample, 4)
        checksum += filtered
        first = second
        second = sample
    }
    print(`stm32h7_sum={checksum}`)
}
```

Return to [GPU and embedded programming](gpu-and-embedded.md) for controller limits, drivers and bus examples.
