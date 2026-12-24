# CH32V307 · Keep four samples

After eleven writes the cursor returns to slot three. Read 8, 9, 10 and 11 in that order.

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
cp boards/ch32v307_evt.toml "$work/board.toml"
cp examples/embedded_mcu/ch32v307_ring.prpl "$work/main.prpl"
target/debug/prpl config --board "$work/board.toml" --json
target/debug/prpl run --vm "$work/main.prpl"
target/debug/prpl build --mcu ch32v307 "$work/main.prpl" -o "$work/embedded.o"
size "$work/embedded.o"
target/debug/prpl build --mcu ch32v307 --emit-c "$work/main.prpl" > "$work/program.c"
cc -O2 -ffreestanding -fno-builtin -I "$work" "$work/program.c" crates/prpl-cli/tests/support/embedded_builtin.c -lm -o "$work/host"
"$work/host"
```

Look for this output twice, once from the VM and once from the host executable.

```text
ch32v307_next=3 samples=8091011
```

## Read the object sizes

| Section | Bytes | Contents |
| --- | ---: | --- |
| Text | 37887 | Code and read-only data |
| Data | 0 | Initialized writable data |
| BSS | 38316 | Storage cleared at startup |

These sizes describe the relocatable object. The final image also needs startup code, linking and a stack.
The [linked ring example](gpu-and-embedded.md#check-the-four-latest-samples) checks reset in a CPU emulator.
Physical reset and serial output remain unverified.

## Check the board assumptions

The `ch32v307-evt` preset declares 65536 bytes of RAM and 262144 bytes of flash.
These labels and logical pins come from the compiler report. Check your board revision before connecting anything.

| Port | Function | Signals in the board file |
| --- | --- | --- |
| `i2c0` | i2c | scl 22, sda 23 |
| `spi0` | spi | cs 4, miso 6, mosi 7, sck 5 |
| `uart0` | uart | rx 10, tx 9 |

## Follow the calculation

The source comes from `examples/embedded_mcu/ch32v307_ring.prpl`. Use the full checkout to resolve any imports.

```prpl local
// Keep the newest four readings as the write position wraps.
fn main() {
    let mut samples = [0, 0, 0, 0]
    let mut cursor = 0
    for value in 1..12 {
        samples[cursor] = value
        cursor = (cursor + 1) % 4
    }
    let mut fingerprint = 0
    for offset in 0..4 {
        fingerprint = fingerprint * 100 + samples[(cursor + offset) % 4]
    }
    print(`ch32v307_next={cursor} samples={fingerprint}`)
}
```

Return to [GPU and embedded programming](gpu-and-embedded.md) for controller limits, drivers and bus examples.
