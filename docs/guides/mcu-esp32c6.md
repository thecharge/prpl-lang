# ESP32-C6 · Count missing packets

The sequence wraps from 255 to zero. Missing packets 1, 2 and 5 raise the count to three.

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
cp boards/esp32c6_devkitc1.toml "$work/board.toml"
cp examples/embedded_mcu/esp32c6_packets.prpl "$work/main.prpl"
target/debug/prpl config --board "$work/board.toml" --json
target/debug/prpl run --vm "$work/main.prpl"
target/debug/prpl build --mcu esp32c6 "$work/main.prpl" -o "$work/embedded.o"
size "$work/embedded.o"
target/debug/prpl build --mcu esp32c6 --emit-c "$work/main.prpl" > "$work/program.c"
cc -O2 -ffreestanding -fno-builtin -I "$work" "$work/program.c" crates/prpl-cli/tests/support/embedded_builtin.c -lm -o "$work/host"
"$work/host"
```

Look for this output twice, once from the VM and once from the host executable.

```text
esp32c6_last=6 missing=3
```

## Read the object sizes

| Section | Bytes | Contents |
| --- | ---: | --- |
| Text | 38749 | Code and read-only data |
| Data | 0 | Initialized writable data |
| BSS | 38608 | Storage cleared at startup |

These sizes describe the relocatable object. The final image also needs startup code, linking and a stack.
The [RAM examples](gpu-and-embedded.md#run-the-esp32-images-in-ram) check application startup in a CPU emulator.
Physical reset and serial output remain unverified.

## Check the board assumptions

The `esp32c6-devkitc-1` preset declares 524288 bytes of RAM and 8388608 bytes of flash.
These labels and logical pins come from the compiler report. Check your board revision before connecting anything.

| Port | Function | Signals in the board file |
| --- | --- | --- |
| `i2c0` | i2c | scl 7, sda 6 |
| `spi0` | spi | cs 18, miso 21, mosi 20, sck 19 |
| `uart0` | uart | rx 17, tx 16 |

## Follow the calculation

The source comes from `examples/embedded_mcu/esp32c6_packets.prpl`. Use the full checkout to resolve any imports.

```prpl local
// Count missing packets across an eight-bit sequence number wrap.
fn main() {
    let mut previous = 253
    let mut missing = 0
    for sequence in [254, 255, 0, 3, 4, 6] {
        let distance = (sequence + 256 - previous) % 256
        if distance > 0 {
            missing += distance - 1
            previous = sequence
        }
    }
    print(`esp32c6_last={previous} missing={missing}`)
}
```

Return to [GPU and embedded programming](gpu-and-embedded.md) for controller limits, drivers and bus examples.
