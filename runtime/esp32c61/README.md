# Build the ESP32-C61 console

This project links the freestanding [PRPL command parser](../../examples/embedded_mcu/uart_console/main.prpl) with a small ESP-IDF UART adapter.
Use the [DevKitC-1 v2.0 schematic](https://dl.espressif.com/dl/schematics/esp32-c61-devkitc-1-schematics_v2.0.pdf)
and the [N8R2 board guide](https://docs.espressif.com/projects/esp-dev-kits/en/latest/esp32c61/esp32-c61-devkitc-1/user_guide.html).
The fitted module is ESP32-C61-WROOM-1 with 8 MiB flash.
The adapter uses the CP2102N UART bridge on GPIO11 TX and GPIO10 RX at 115200 baud, 8N1.
Keep the boot straps, flash, PSRAM and native USB pins free.
The [pin table](sdk.toml) generates the PRPL board preset with `python3 -B runtime/esp32c61/board.py`.

## Prepare a separate SDK directory

Use Linux x86-64, Python 3.12 with venv, CMake 3.28, Git, curl and unzip.
The [official v6.1.1 release archive](https://github.com/espressif/esp-idf/releases/tag/v6.1.1) includes the ESP-IDF submodules.
Run these commands once in the PRPL root. Use an empty directory for the SDK.
Set `PRPL_C61_SDK` to reuse that directory from another checkout.

```bash
set -eu
export PRPL_C61_SDK="${PRPL_C61_SDK:-$PWD/target/c61-sdk}"
export IDF_PATH="$PRPL_C61_SDK/esp-idf-v6.1.1"
export IDF_TOOLS_PATH="$PRPL_C61_SDK/tools"
export IDF_PYTHON_ENV_PATH="$PRPL_C61_SDK/venv"
mkdir -p "$PRPL_C61_SDK/downloads" "$IDF_TOOLS_PATH" "$IDF_PYTHON_ENV_PATH"
archive="$PRPL_C61_SDK/downloads/esp-idf-v6.1.1.zip"
curl --fail --location https://github.com/espressif/esp-idf/releases/download/v6.1.1/esp-idf-v6.1.1.zip -o "$archive"
printf '%s  %s\n' 07572e75dd4ea96aea493af1614f3314ea90c5e205259b485d2c809e8d45986d "$archive" | sha256sum --check -
unzip -qn "$archive" -d "$PRPL_C61_SDK"
python3 "$IDF_PATH/tools/idf_tools.py" --non-interactive install --targets=esp32c61 \
    riscv32-esp-elf@esp-15.2.0_20251204 esp-rom-elfs@20260528
python3 "$IDF_PATH/tools/idf_tools.py" --non-interactive install-python-env --features=core
"$IDF_PYTHON_ENV_PATH/bin/python" -m pip install ninja==1.13.0
"$IDF_PYTHON_ENV_PATH/bin/python" -m pip check
```

## Verify a local image

Run these commands from the PRPL root with a built CLI and a fresh output directory.
The delivery gate also builds this image. Both commands leave the board untouched.

```bash
python3 -B tests/hooks/test_c61_sdk.py target/debug/prpl
python3 -B runtime/esp32c61/build.py target/debug/prpl "$PRPL_C61_SDK" target/c61-console
```

Read `console.json` in the output directory. It records the candidate, component digests, addresses,
SDK and memory limits. The checker verifies both image headers, startup symbols, and the ELF digest.
It also checks the factory partition, UART configuration, and compiled RISC-V options.
The main stack and alignment padding count against internal SRAM. The remaining bytes must also
support SDK tasks and heap allocations. Check actual stack and heap minima during operation.
PSRAM is tested at boot when present. Its size contributes zero bytes to the application budget.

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

## Read the console

The boot line starts with `PRPL_BOOT` and includes the target, run ID, and ELF SHA-256.
It also reports detected PSRAM bytes and the initial 1,000 ms sampling period. Check that ELF digest against the receipt before sending commands.
A frame starts with `7e` in hex. The next byte counts payload bytes. The sum of that count,
the payload and the trailing checksum must be zero modulo 256. Integers are little-endian.

| Payload tag in hex | Remaining fields |
| --- | --- |
| 00 | Read the current period |
| 01 | Set a 16-bit period in milliseconds, from 10 through 60,000 |
| 81 | Status byte and effective 16-bit period. A zero status indicates success |
| 82 | 32-bit boot ID, 16-bit serial number and low 16 bits of uptime in milliseconds |
| 83 | Boot ID, next serial number, 32-bit uptime, period, missed intervals, minimum free heap and minimum free main stack |

The health counters after the period are 32-bit values. The last two count bytes.
Uptime exercises the transfer without needing an external sensor. Verify firmware recovery and
get approval for the specific image before programming a physical device.


## Replay the board data without a device

Run these commands from the PRPL checkout on Linux. They never open a port.

```bash
cargo build --locked -p prpl-cli
python3 -B tests/hooks/test_c61_sdk.py target/debug/prpl
python3 -B scripts/c61_results.py
uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_c61_filter.py target/debug/prpl
```

The [capture files](../../benchmarks/embedded/c61/) contain the console banner, command bytes,
host receive timestamps and pairs of sample and health frames. The offline build manifest records
`physical_run: false` because the linker never touches the device. Match the manifest SHA-256
with `uart.json` and the ELF SHA-256 with each banner to identify the tested image.

The host validates the raw frames, command acknowledgements, sequence and timing counters.
The board sends one 12-byte reading and one 28-byte health frame every 10 ms.
Measure the received rate across complete intervals. The host clock includes the USB bridge and
OS scheduling. Board uptime resolves milliseconds. These measurements do not establish submillisecond pin timing.
ESP-IDF reports the main task's [minimum free stack in bytes](https://docs.espressif.com/projects/esp-idf/en/v6.1.1/esp32c61/api-reference/system/freertos_idf.html)
and the [heap low watermark](https://docs.espressif.com/projects/esp-idf/en/v6.1.1/esp32c61/api-reference/system/heap_debug.html).
The free heap reading includes earlier allocations during boot.

The final command runs the [PRPL filter](../../examples/embedded_mcu/telemetry_replay/filter.prpl)
on a simulated RV32 CPU using a 512-byte sample buffer. It checks every result against an independent
host calculation, including the last partial batch. The physical board supplied the inputs to this replay.


## Onboard button and RGB LED

The optional panel build is separate from the UART console. On the DevKitC-1 v2.0 the
[schematic](https://dl.espressif.com/dl/schematics/esp32-c61-devkitc-1-schematics_v2.0.pdf)
shows a WS2812B at D6 on GPIO8 and an active-low BOOT switch on GPIO9.
Both pins have a [boot function](https://docs.espressif.com/projects/esp-dev-kits/en/latest/esp32c61/esp32-c61-devkitc-1/user_guide.html).
Keep BOOT released through every reset. Leave both pins free of external hardware.

Build into a fresh directory using the same SDK as the UART console.
These two commands leave the board untouched.

```bash
python3 -B tests/hooks/test_c61_panel.py target/debug/prpl
python3 -B runtime/esp32c61/build.py target/debug/prpl "$PRPL_C61_SDK" target/c61-panel --panel
```

The build produces `panel.json`. The host test checks the [PRPL program](panel/main.prpl)
with bouncing inputs across a timer wrap. It also checks each encoded LED byte.
The [SPI master](https://docs.espressif.com/projects/esp-idf/en/v6.1.1/esp32c61/api-reference/peripherals/spi_master.html)
sends a single DMA transfer with GPIO8 as the only output. Four SPI bits at 3.2 MHz
encode one data bit in 1.25 microseconds. The two codes are `1000` and `1100`.
Each transfer holds the line low for 320 microseconds on both sides of the 24 data bits.
The driver sends green, red and blue in that order, most significant bit first.
See the [WS2812B timing and data diagrams on pages 4 and 5](https://www.world-semi.com/downloads/datasheets/en/ws2812b-v6-1.0.pdf).
The schematic gives the part family. A wire encoding check cannot establish which colours appeared.

The following procedure needs a verified recovery image, separate permission for the
specific panel firmware and someone at the board. The receiver checks the boot ELF
identity before starting the exercise. After startup, look for dim red, green and blue
for 1.5 seconds each. Wait for the light to go out, then hold BOOT briefly and let go.
Expect dim white during a press and darkness after release. Do not touch RESET.
The session ends after 6,000 samples, about one minute. Record the observed colours
separately. Verify the whole flash after restoring the original image.

Replay a saved panel trace offline with `python3 -B runtime/esp32c61/panel_trace.py target/c61-panel/panel.json trace.txt`.
The checker recomputes 30 ms debounce from the raw readings and checks sample sequence and timing.
It also expects a complete press and release after the colour sequence.
Its output lists lamp requests. A physical observation is still required.
