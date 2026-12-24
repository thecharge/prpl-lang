# ESP32-C61 · Read CAN and USB packets

A CAN FD length code of 9 represents 12 bytes. The USB request asks for 18 bytes.
Endpoint address 129 names endpoint one in the device to host direction.

**Physical board results unavailable for this calculation.** The output below comes from the VM and a host executable.
The object sizes describe compiled code. Serial readings and pin timings need a board run.

## Run the calculation

Use Linux with Rust, Zig 0.14.0, a C compiler and GNU binutils.
Run the commands from the PRPL checkout. The VM runs the source first.
The compiler then builds a target object and emits the same program in C.
The final two commands compile and run that C on your computer.

```bash
cargo build --locked -p prpl-cli
work="$(mktemp -d)"
target/debug/prpl config --board boards/esp32c61_devkitc1_v2.toml --json
target/debug/prpl run --vm examples/embedded_mcu/bus_inspector/main.prpl
target/debug/prpl build --mcu esp32c61 examples/embedded_mcu/bus_inspector/main.prpl -o "$work/embedded.o"
size "$work/embedded.o"
target/debug/prpl build --mcu esp32c61 --emit-c examples/embedded_mcu/bus_inspector/main.prpl > "$work/program.c"
cc -O2 -ffreestanding -fno-builtin -I "$work" "$work/program.c" crates/prpl-cli/tests/support/embedded_builtin.c -lm -o "$work/host"
"$work/host"
```

Look for this output twice, once from the VM and once from the host executable.

```text
CAN FD id=291 dlc=9 valid=true accepted=true
USB request=6 value=256 length=18
USB endpoint offset=9 address=129
```

## Read the object sizes

| Section | Bytes | Contents |
| --- | ---: | --- |
| Text | 71212 | Code and read-only data |
| Data | 0 | Initialized writable data |
| BSS | 38608 | Storage cleared at startup |

These sizes describe the relocatable object. The final image also needs startup code, linking and a stack.
This example decodes stored packets. It never sends a CAN frame or enumerates a USB device.
Use the UART console (`runtime/esp32c61/README.md`) to check firmware build and timing on the ESP32-C61-DevKitC-1 v2.0 with a WROOM-1 N8R2 module.

## Check the board assumptions

The `esp32c61-devkitc-1-v2-n8r2` preset declares 327680 bytes of RAM and 8388608 bytes of flash.
These labels and logical pins come from the compiler report. Check your board revision before connecting anything.

| Port | Function | Signals in the board file |
| --- | --- | --- |
| `uart0` | uart | rx 10, tx 11 |
| `usb` | usb_serial_jtag | dm 12, dp 13 |

## Follow the calculation

The source comes from `examples/embedded_mcu/bus_inspector/main.prpl`. Use the full checkout to resolve any imports.

```prpl local
use `peripherals`

fn main() {
    let payload = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
    let code = peripherals.can_dlc(len(payload), true) or -1
    let frame = { id: 291, extended: false, fd: true, remote: false, brs: true, dlc: code }
    let valid = peripherals.can_frame_valid(frame, payload)
    let accepted = peripherals.can_matches(frame.id, false, 288, false, 2032)
    print(`CAN FD id={frame.id} dlc={code} valid={valid} accepted={accepted}`)
    let setup = peripherals.usb_setup([128, 6, 0, 1, 0, 0, 18, 0]) or return
    print(`USB request={setup.request} value={setup.value} length={setup.length}`)
    let descriptors = [9, 4, 0, 0, 1, 255, 0, 0, 0, 7, 5, 129, 2, 64, 0, 0]
    let offset = peripherals.usb_descriptor_offset(descriptors, 5, 0) or -1
    if offset >= 0 {
        let address = descriptors[offset + 2]
        print(`USB endpoint offset={offset} address={address}`)
    }
}
```

## Flash the DevKitC-1 board

Build the UART console or the NeoPixel panel image first with `runtime/esp32c61/build.py`.
On DevKitC-1 v2.0, the WS2812B NeoPixel RGB LED uses GPIO8 (`D6`).
Flash a built image and open the serial console with `idf.py` or `esptool`.

```bash
idf.py -C runtime/esp32c61 -B target/c61-console -p /dev/ttyUSB0 flash monitor
esptool --chip esp32c61 -p /dev/ttyUSB0 -b 460800 --before default-reset --after hard-reset \
    write-flash --flash-mode dio --flash-freq 80m --flash-size 8MB \
    0x0 target/c61-console/bootloader/bootloader.bin \
    0x8000 target/c61-console/partition_table/partition-table.bin \
    0x10000 target/c61-console/prpl_console.bin
```

Replace `target/c61-console` with `target/c61-panel` to flash the GPIO8 NeoPixel panel build.
Verify firmware recovery and image digests before flashing a physical board.

Return to [GPU and embedded programming](gpu-and-embedded.md) for controller limits, drivers and bus examples.
