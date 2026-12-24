# ESP32-C3 · Encode a sensor packet

The three input integers represent tenths of a degree, tenths of a percent and millivolts.
The field named `crc` contains a weighted sum modulo 65535.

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
cp boards/esp32c3_devkitm1.toml "$work/board.toml"
cp examples/embedded_mcu/esp32c3_telemetry_node.prpl "$work/main.prpl"
target/debug/prpl config --board "$work/board.toml" --json
target/debug/prpl run --vm "$work/main.prpl"
target/debug/prpl build --mcu esp32c3 "$work/main.prpl" -o "$work/embedded.o"
size "$work/embedded.o"
target/debug/prpl build --mcu esp32c3 --emit-c "$work/main.prpl" > "$work/program.c"
cc -O2 -ffreestanding -fno-builtin -I "$work" "$work/program.c" crates/prpl-cli/tests/support/embedded_builtin.c -lm -o "$work/host"
"$work/host"
```

Look for this output twice, once from the VM and once from the host executable.

```text
esp32c3_temp=245 mv=3312 crc=61021
```

## Read the object sizes

| Section | Bytes | Contents |
| --- | ---: | --- |
| Text | 3643 | Code and read-only data |
| Data | 8 | Initialized writable data |
| BSS | 21916 | Storage cleared at startup |

These sizes describe the relocatable object. The final image also needs startup code, linking and a stack.
The [RAM examples](gpu-and-embedded.md#run-the-esp32-images-in-ram) check application startup in a CPU emulator.
Physical reset and serial output remain unverified.

## Check the board assumptions

The `esp32c3-devkitm-1` preset declares 409600 bytes of RAM and 4194304 bytes of flash.
These labels and logical pins come from the compiler report. Check your board revision before connecting anything.

| Port | Function | Signals in the board file |
| --- | --- | --- |
| `i2c0` | i2c | scl 5, sda 4 |
| `spi0` | spi | cs 10, miso 2, mosi 7, sck 6 |
| `uart0` | uart | rx 20, tx 21 |

## Follow the calculation

The source comes from `examples/embedded_mcu/esp32c3_telemetry_node.prpl`. Use the full checkout to resolve any imports.

```prpl local
// Bare-metal Espressif ESP32-C3 (RISC-V32 IMC) deterministic sensor packet encoder.
// Zero heap, zero OS syscalls, 16 KB static fixed_slab.
fn checksum16(a: int, b: int, c: int): int {
    return (a * 31 + b * 17 + c * 13) % 65535
}

fn main() {
    let temp_c10 = 245
    let humid_p10 = 610
    let mv = 3312
    let crc = checksum16(temp_c10, humid_p10, mv)
    print(`esp32c3_temp={temp_c10} mv={mv} crc={crc}`)
}
```

Return to [GPU and embedded programming](gpu-and-embedded.md) for controller limits, drivers and bus examples.
