"""Render guides from checked object sections, host output and compiler board reports."""

from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
GUIDES = ROOT / "docs/guides"
LESSONS = {
    "ch32v003": ("CH32V003", "Calculate a duty cycle",
                 "Step five of ten gives 500 thousandths. Sum all eleven steps from zero to ten."),
    "ch32v307": ("CH32V307", "Keep four samples",
                 "After eleven writes the cursor returns to slot three. Read 8, 9, 10 and 11 in that order."),
    "esp32c3": ("ESP32-C3", "Encode a sensor packet",
                "The three input integers represent tenths of a degree, tenths of a percent and millivolts.\n"
                "The field named `crc` contains a weighted sum modulo 65535."),
    "esp32c6": ("ESP32-C6", "Count missing packets",
                "The sequence wraps from 255 to zero. Missing packets 1, 2 and 5 raise the count to three."),
    "esp32c61": ("ESP32-C61", "Read CAN and USB packets",
                 "A CAN FD length code of 9 represents 12 bytes. The USB request asks for 18 bytes.\n"
                 "Endpoint address 129 names endpoint one in the device to host direction."),
    "rp2040": ("RP2040", "Adjust a simulated motor",
               "Each step uses the current error, accumulated error and change in error.\n"
               "The simulated position reaches 510 after eight steps toward a target of 500."),
    "stm32f4": ("STM32F4", "Limit a noisy reading",
                "Clamp each sample to 0 through 255. Give the previous estimate three times the weight of the new sample."),
    "stm32h7": ("STM32H7", "Smooth three consecutive readings",
                "Start with two copies of 120. Give the middle reading double weight and divide by four.\n"
                "The program adds all six filtered results."),
}


def ports(report):
    info = report["board"]
    rows = []
    for name, port in report["ports"].items():
        signals = ", ".join(f"{key} {pin}" for key, pin in port["signals"].items())
        rows.append(f"| `{name}` | {port['kind']} | {signals} |")
    return f"""The `{info['name']}` preset declares {info['ram_bytes']} bytes of RAM and {info['flash_bytes']} bytes of flash.
These labels and logical pins come from the compiler report. Check your board revision before connecting anything.

| Port | Function | Signals in the board file |
| --- | --- | --- |
""" + "\n".join(rows)


def guide(chip, source, board, report, sizes, output):
    label, task, explanation = LESSONS[chip]
    path = source.relative_to(ROOT)
    commands = [
        "cargo build --locked -p prpl-cli",
        'work="$(mktemp -d)"',
    ]
    entry = str(path)
    if chip == "esp32c61":
        commands.append(f'target/debug/prpl config --board {board.relative_to(ROOT)} --json')
    else:
        commands += [f'cp {board.relative_to(ROOT)} "$work/board.toml"',
                     f'cp {path} "$work/main.prpl"',
                     'target/debug/prpl config --board "$work/board.toml" --json']
        entry = '"$work/main.prpl"'
    commands += [
        f"target/debug/prpl run --vm {entry}",
        f'target/debug/prpl build --mcu {chip} {entry} -o "$work/embedded.o"',
        'size "$work/embedded.o"',
        f'target/debug/prpl build --mcu {chip} --emit-c {entry} > "$work/program.c"',
        'cc -O2 -ffreestanding -fno-builtin -I "$work" "$work/program.c" crates/prpl-cli/tests/support/embedded_builtin.c -lm -o "$work/host"',
        '"$work/host"',
    ]
    text, data, bss = sizes
    execution = "A linked image, a reset test and physical serial output remain unverified."
    if chip == "esp32c61":
        execution = ("This example decodes stored packets. It never sends a CAN frame or enumerates a USB device.\n"
                     "Use the UART console (`runtime/esp32c61/README.md`) to check firmware build and timing "
                     "on the ESP32-C61-DevKitC-1 v2.0 with a WROOM-1 N8R2 module.")
    if chip in ("esp32c3", "esp32c6"):
        execution = ("The [RAM examples](gpu-and-embedded.md#run-the-esp32-images-in-ram) check application startup in a CPU emulator.\n"
                     "Physical reset and serial output remain unverified.")
    if chip in ("stm32f4", "stm32h7", "rp2040"):
        execution = ("The [linked examples](gpu-and-embedded.md#run-the-cortex-m-examples-from-reset) check reset in a CPU emulator.\n"
                     "Physical reset and serial output remain unverified.")
    if chip == "ch32v307":
        execution = ("The [linked ring example](gpu-and-embedded.md#check-the-four-latest-samples) checks reset in a CPU emulator.\n"
                     "Physical reset and serial output remain unverified.")
    if chip == "ch32v003":
        execution = ("The [linked PWM walkthrough](gpu-and-embedded.md#fit-a-pwm-calculation-in-2-kib) also checks reset in a CPU emulator.\n"
                     "Physical reset and pin output remain unverified.")
    flashing = ""
    if chip == "esp32c61":
        flashing = """
## Flash the DevKitC-1 board

Build the UART console or the NeoPixel panel image first with `runtime/esp32c61/build.py`.
On DevKitC-1 v2.0, the WS2812B NeoPixel RGB LED uses GPIO8 (`D6`).
Flash a built image and open the serial console with `idf.py` or `esptool`.

```bash
idf.py -C runtime/esp32c61 -B target/c61-console -p /dev/ttyUSB0 flash monitor
esptool --chip esp32c61 -p /dev/ttyUSB0 -b 460800 --before default-reset --after hard-reset \\
    write-flash --flash-mode dio --flash-freq 80m --flash-size 8MB \\
    0x0 target/c61-console/bootloader/bootloader.bin \\
    0x8000 target/c61-console/partition_table/partition-table.bin \\
    0x10000 target/c61-console/prpl_console.bin
```

Replace `target/c61-console` with `target/c61-panel` to flash the GPIO8 NeoPixel panel build.
Verify firmware recovery and image digests before flashing a physical board.
"""
    return f"""# {label} · {task}

{explanation}

**Physical board results unavailable{' for this calculation' if chip == 'esp32c61' else ''}.** The output below comes from the VM and a host executable.
The object sizes describe compiled code. Serial readings and pin timings need a board run.

## Run the calculation

Use Linux with Rust, Zig 0.14.0, a C compiler and GNU binutils.
Run the commands from the PRPL checkout. The VM runs the source first.
The compiler then builds a target object and emits the same program in C.
The final two commands compile and run that C on your computer.

```bash
{chr(10).join(commands)}
```

Look for this output twice, once from the VM and once from the host executable.

```text
{output.rstrip()}
```

## Read the object sizes

| Section | Bytes | Contents |
| --- | ---: | --- |
| Text | {text} | Code and read-only data |
| Data | {data} | Initialized writable data |
| BSS | {bss} | Storage cleared at startup |

These sizes describe the relocatable object. The final image also needs startup code, linking and a stack.
{execution}

## Check the board assumptions

{ports(report)}

## Follow the calculation

The source comes from `{path}`. Use the full checkout to resolve any imports.

```prpl local
{source.read_text().rstrip()}
```
{flashing}
Return to [GPU and embedded programming](gpu-and-embedded.md) for controller limits, drivers and bus examples.
"""


def verify_guides(receipts, write=False):
    if set(receipts) != set(LESSONS):
        raise ValueError("Build and check every MCU before generating guides")
    generated = {GUIDES / f"mcu-{chip}.md": guide(chip, *row) for chip, row in receipts.items()}
    for path, body in generated.items():
        if write:
            path.write_text(body)
        elif not path.exists() or path.read_text() != body:
            raise ValueError(f"{path.name} differs from its board report, source or measured build")
    if set(GUIDES.glob("mcu-*.md")) != generated.keys():
        raise ValueError("A published MCU guide has no measured build")
