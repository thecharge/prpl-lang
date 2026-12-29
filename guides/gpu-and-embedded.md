# GPU kernels and embedded boards

## Where did the examples run?

Start with the packet inspector for embedded work or [calculate four values](#5-check-a-vector-calculation-and-inspect-its-shader) for GPU work.
You can check both answers on your computer. Each row separates the available check from the missing measurement.

| Target | What you can check here | Physical device results |
| --- | --- | --- |
| CAN and USB | The inspector decodes known bytes in memory. | Unavailable for bus traffic and enumeration |
| Microcontrollers | Each processor guide compares VM and host output and reports object sizes. | Unavailable for board output and timing |
| WebGPU | A software adapter ran the shader and returned the values. | Unavailable for hardware timing |
| NVIDIA CUDA | The assembler accepted PTX. A test driver exercised the loader. | Unavailable for device readback and timing |
| AMD ROCm | The compiler produced code objects for two architectures. | Unavailable for device readback and timing |

An unavailable result means we have no matching physical run. Keep CPU and emulator measurements separate.

## 1. Inspect CAN and USB packets on your computer

Start with the bus inspector in the alpha.8 checkout. It processes fixed input bytes without opening a device.
From the repository root, build the local compiler and run the example.

```bash
cargo build --locked -p prpl-cli
target/debug/prpl run --vm examples/embedded_mcu/bus_inspector/main.prpl
target/debug/prpl run examples/embedded_mcu/bus_inspector/main.prpl
```

The first run uses the virtual machine. The second compiles native C11. Both print the same three lines.

```text
CAN FD id=291 dlc=9 valid=true accepted=true
USB request=6 value=256 length=18
USB endpoint offset=9 address=129
```

1. The CAN FD frame carries 12 bytes. Its four-bit data length code is 9. The identifier passes the filter for IDs 288 through 303.
2. The USB host requests the device descriptor. The setup packet encodes the value 256 as two bytes, low byte first. The host asks for 18 bytes.
3. The next sample contains an interface descriptor followed by an endpoint descriptor at byte 9. Address 129 means endpoint 1 sends data to the host.

Try removing the last payload byte in a copy. Eleven bytes have no exact CAN FD code, so frame validation fails. The ID still passes the filter.

The example imports `peripherals` from `runtime/embedded`. Its package file declares the path relative to the example directory.

```toml
[dependencies]
peripherals = { path = "../../../runtime/embedded" }
```

Use `can_frame_valid` to check a frame and `can_prescaler` to check whether a proposed timing divides the clock exactly.
Use `usb_setup` for requests and `usb_descriptor_offset` to find a descriptor after checking the whole chain.
Check the descriptor's own length before reading any class-specific field.
For a LIN serial bus, use `lin_id` to verify parity and `lin_checksum` to check the response against the received checksum.
Run the boundary and recovery cases with `target/debug/prpl test runtime/embedded/peripherals_test.prpl`.

## 2. Choose a microcontroller and declare its ports

Build the same example for two processors without plugging in a board.

```bash
target/debug/prpl build --mcu esp32c61 examples/embedded_mcu/bus_inspector/main.prpl -o target/c61.o
target/debug/prpl build --mcu rp2040 examples/embedded_mcu/bus_inspector/main.prpl -o target/pico.o
```

Each command writes a relocatable object. Booting a board also requires startup code, a linker script, runtime support and device drivers.
The eight preset files in `boards/` describe particular boards. Selecting `--mcu esp32c61` chooses the RV32IMAC processor.
The UART console and packet inspector select `esp32c61_devkitc1_v2.toml` for the DevKitC-1 v2.0 with WROOM-1 N8R2.
This profile reserves GPIO7–9 for boot strapping and GPIO14–21 for SPI memory. The serial bridge uses TX11 and RX10.

| Target | Integrated CAN declaration | USB declaration |
| --- | --- | --- |
| `esp32c3`, `esp32c6` | `can` | `usb_serial_jtag` |
| `esp32c61` | None | `usb_serial_jtag` |
| `stm32f4`, `ch32v307` | `can` | `usb_device` or `usb_host` |
| `stm32h7` | `can` or `can_fd` | `usb_device` or `usb_host` |
| `rp2040` | None | `usb_device` or `usb_host` |
| `ch32v003` | None | None |

These are compiler checks for the represented parts. Confirm the exact chip, board wiring and driver before using a port.
A USB serial debug interface cannot implement a custom keyboard. An external USB to UART bridge identifies the bridge alone.
For CAN on ESP32-C61, plan for an external controller and transceiver. That driver is still pending.

### Build a complete example

Each guide shows the source, compiler commands, two observed outputs and the target object sizes.
The host executable checks the calculation without touching a board.

| Processor | What you can check |
| --- | --- |
| [ESP32-C3](mcu-esp32c3.md) | Combine three sensor values into a packet checksum. |
| [ESP32-C6](mcu-esp32c6.md) | Count lost packets across a sequence number wrap. |
| [ESP32-C61](mcu-esp32c61.md) | Decode CAN FD and USB fields from captured bytes. |
| [CH32V003](mcu-ch32v003.md) | Sum a duty cycle ramp and follow reset in a CPU emulator. |
| [CH32V307](mcu-ch32v307.md) | Recover the four latest samples from a circular buffer. |
| [RP2040](mcu-rp2040.md) | Adjust the position of a simulated motor. |
| [STM32F4](mcu-stm32f4.md) | Limit a sensor sample before averaging it. |
| [STM32H7](mcu-stm32h7.md) | Smooth three consecutive readings. |

### Inspect a preset before building

Use the Markdown report for a quick comparison. Use JSON for the actual pin numbers.

```bash
target/debug/prpl config --board boards/rp2040_pico.toml --markdown
target/debug/prpl config --board boards/esp32c6_devkitc1.toml --json
```

The Pico report lists USB host support with zero declared host ports. This means the controller exists but the file supplies no such port.
The C6 file declares UART transmit on GPIO16 and receive on GPIO17.
An unknown silicon entry appears as `null` in JSON. It means the compiler has no specific rule for that controller on this chip.
Reading a file leaves driver, compilation and physical results unverified.

### Select a board for an embedded build

Copy a matching preset such as `boards/esp32c3_devkitm1.toml` to `board.toml` beside your source.
Alternatively, set `board` in the package file relative to its directory. This example assumes the preset is in a local `boards` directory.

```toml
[build]
board = "boards/esp32c3_devkitm1.toml"

[memory]
supported = ["tree", "fixed_slab"]
preferred = "tree"
spill_policy = "forbid"
```

Run `prpl build --profile embedded main.prpl -o main.o` in that project with the local compiler.
In each directory the package selection takes precedence over `board.toml`. A missing selected file stops the build.
A conflicting `--mcu` also stops the build. The fixed memory arena must fit below the declared RAM size.

Open `main.h` after a successful board build. Compare `PRPL_OBJECT_LOAD_BYTES` with `PRPL_BOARD_FLASH_BYTES`.
Add `PRPL_BOARD_STACK_BYTES` to `PRPL_OBJECT_STATIC_BYTES` and compare the sum with `PRPL_BOARD_RAM_BYTES`.
The compiler makes both checks before replacing the output. It includes the required driver objects.

Initialized variables use flash for their initial values and RAM while the program runs.
Zeroed buffers need only RAM. Set `stack_bytes` under `[board]` to reserve stack space.
Zero in the header means the board declares no reserve.
Use the final linker map to check alignment, startup code and compiler helpers.

### Check a driver before building

Imagine your application calls a C function named `board_rx` to read one byte from `uart0`.
The port declaration gives you the pin numbers. You still need code that reads the UART.
Add these lines to tell the compiler which function the application needs.

```toml
[build.drivers]
uart0 = ["board_rx"]
```

Declare `board_rx` as an external function in your PRPL source.
In the board file, specify the matching object relative to that file.

```toml
[drivers]
uart0 = "uart.o"
```

An embedded build now checks the object before writing C or machine code.
It checks the CPU family, calling convention flags and exported function name.
A variable named `board_rx` fails. A reference to a function in a different object also fails.
The compiler emits the application object separately. Include the driver object when linking firmware.
Check the function signature against the generated header. Object symbols alone cannot verify parameter types.

Run the following test from the checkout. It builds stand-in drivers for RP2040 and ESP32-C6.
It rejects the incompatible objects and checks that the linker resolves the function with each corrected driver.

```bash
cargo test --locked -p prpl-cli --test embedded_boards require_real_driver_functions_before_emitting_board_code
```

### Fit a PWM calculation in 2 KiB

The CH32V003 example calculates a duty cycle in thousandths. At step 5 of 10 the output is 500.
The eleven steps from 0 to 10 add up to 5,500. The example runs the calculation without driving a pin.

Use Linux with Rust, Zig 0.14.0, GNU binutils, Python 3.11 or later and uv.
Run these commands from the checkout root. The first uv run downloads the named Python packages if needed.

```bash
cargo build --locked -p prpl-cli
target/debug/prpl run --vm examples/embedded_mcu/wch_ch32v_pwm_control.prpl
uv run --no-project --with pyelftools==0.32 python -B scripts/link_ch32v.py target/debug/prpl target/pwm
cat target/pwm/memory.json
uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_pwm_firmware.py target/debug/prpl
```

Look for `wch_ch32v_duty_sum=5500` from the VM and the RV32 emulator.
The linker reads the sizes in `boards/ch32v003_evt.toml` and creates `firmware.elf`, `firmware.ld` and `firmware.map` under `target/pwm`.
The map gives each symbol a run address and a load address.
For example, the initial values for `.data` live in flash. Reset copies those values to RAM before calling PRPL.

The first word jumps to `reset`. It sets the stack pointer, installs the vector table, copies data and clears `.bss`.
The code calls `prpl_embedded_run` with interrupts masked. Unhandled interrupts point to a stop loop.
The emulator reads the output buffer and two telemetry records at the stop loop. This checks CPU execution only.

| Region | Bytes in this build | How to check |
| --- | ---: | --- |
| Flash | 9,716 | Read `__flash_end`. The board allows 16,384 bytes. |
| Static RAM | 1,240 | Subtract the RAM base from `__bss_end`. This includes alignment and the buffers below. |
| Stack | 768 | Subtract `__stack_bottom` from `__stack_top`. This run used 280 bytes. |
| Unused RAM | 40 | Subtract static RAM and reserved stack from 2,048. |

Static RAM includes a 1,024-byte slab, four 12-byte telemetry records and two 64-byte text buffers.
Each text buffer holds up to 63 bytes plus a terminator. Keep the output short.
The board file names a GPIO output `led` on logical pin 1 with active-low polarity.
To drive it, a board driver must configure the pin and translate an on request to a low level.
This project leaves the GPIO registers untouched.

Try a larger slab. The first command below should fail because the slab now overlaps the reserved stack.
The previous image stays intact. The second command restores the working configuration.

```bash
uv run --no-project --with pyelftools==0.32 python -B scripts/link_ch32v.py target/debug/prpl target/pwm --slab-bytes 1152
uv run --no-project --with pyelftools==0.32 python -B scripts/link_ch32v.py target/debug/prpl target/pwm --slab-bytes 1024
```

See the WCH [memory layout](https://github.com/openwch/ch32v003/blob/main/EVT/EXAM/SRC/Ld/Link.ld) and [vector assignments](https://github.com/openwch/ch32v003/blob/main/EVT/EXAM/SRC/Startup/startup_ch32v00x.S).

### Run the ESP32 images in RAM

The [C3 example](mcu-esp32c3.md) checks a sensor message. The [C6 example](mcu-esp32c6.md) counts missing packets after a sequence number wraps.
Build both images on Linux using Zig 0.14.0, GNU binutils and `uv`. These commands never open a serial port.

```sh
for chip in esp32c3 esp32c6; do
    uv run --no-project --with pyelftools==0.32 --with esptool==5.1.0 python -B scripts/link_esp.py target/debug/prpl "$chip" "target/$chip"
    uv run --no-project --with esptool==5.1.0 esptool --chip "$chip" image-info "target/$chip/firmware.bin"
    cat "target/$chip/memory.json"
done
uv run --no-project --with pyelftools==0.32 --with esptool==5.1.0 --with unicorn==2.1.4 python -B tests/hooks/test_esp_firmware.py target/debug/prpl
```

Expect two load segments and a valid checksum for each image.
The emulator loads the [image](https://docs.espressif.com/projects/esptool/en/latest/esp32c3/advanced-topics/firmware-image-format.html) and starts at `reset` with dirty RAM.
Look for `crc=61021` on C3 and `missing=3` on C6.
The recovery test deliberately overlaps the stack with static storage. Expect a linker error followed by a successful rebuild.

The [C3 memory map](https://github.com/espressif/esp-idf/blob/v5.4.2/components/esp_system/ld/esp32c3/memory.ld.in) gives two addresses to the same RAM.
The [C6 memory map](https://github.com/espressif/esp-idf/blob/v5.4.2/components/esp_system/ld/esp32c6/memory.ld.in) uses a shared address range.
Both examples reserve the first 64 KiB of a 256 KiB application window for code.
The next 192 KiB holds constants, data, the slab, output buffers, telemetry and a 4 KiB stack.
In `memory.json`, `flash` counts the complete application image including headers and padding.
It excludes a bootloader and partition table. Keep these images for local testing.
The emulator starts after loading. It leaves boot ROM behavior, watchdog timing and physical serial output unverified.

### Check the four latest samples

The [CH32V307 example](mcu-ch32v307.md) writes eleven samples into four slots.
Compare its VM output with the linked program in a CPU emulator.

```sh
target/debug/prpl run --vm examples/embedded_mcu/ch32v307_ring.prpl
uv run --no-project --with pyelftools==0.32 python -B scripts/link_ch32v.py target/debug/prpl target/ring --mcu ch32v307
cat target/ring/memory.json
uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_pwm_firmware.py target/debug/prpl
```

Expect `ch32v307_next=3 samples=8091011`. Slot three holds the oldest sample, eight. Slot two holds the newest, eleven.
The image used 32,452 bytes of flash and 38,560 bytes of static RAM.
The deepest observed stack used 656 of the reserved 4,096 bytes.
Check the board configuration before using these figures.
The preset requires 256 KiB of flash and 64 KiB of RAM.
See the WCH [memory options](https://github.com/openwch/ch32v307/blob/main/EVT/EXAM/SRC/Ld/Link.ld) and [D8C vector table](https://github.com/openwch/ch32v307/blob/main/EVT/EXAM/SRC/Startup/startup_ch32v30x_D8C.S).
Physical reset and serial output remain unverified.

### Run the Cortex-M examples from reset

The [F4 example](mcu-stm32f4.md) smooths six sensor values. The [H7 example](mcu-stm32h7.md) adds six filtered values.
The [Pico example](mcu-rp2040.md) calculates eight control steps for a simulated motor.
Build the images on Linux using Zig 0.14.0, GNU binutils and `uv`.
The first Pico build downloads [rp2040-boot2 0.3.0](https://docs.rs/rp2040-boot2/0.3.0/rp2040_boot2/) into `target` and checks the archive and boot code.
Run the test to check the images in a CPU emulator.

```sh
for chip in stm32f4 stm32h7 rp2040; do
    uv run --no-project --with pyelftools==0.32 python -B scripts/link_cortex_m.py target/debug/prpl "$chip" "target/$chip"
    cat "target/$chip/memory.json"
done
uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_cortex_firmware.py target/debug/prpl
```

Open `firmware.map` beside `memory.json`. The first vector word gives the initial stack pointer.
The next word points to `reset`. Startup copies initialized data from flash and clears the remaining static storage.
Then `prpl_embedded_run` calls the program. Check the filter results `stm32f4_filtered=153` and `stm32h7_sum=797`.
The Pico program prints `rp2040_measured=510 last_pwm=184`.

| Image | Flash bytes | Static RAM bytes | Stack reserve | Unused RAM bytes | Deepest observed stack |
| --- | ---: | ---: | ---: | ---: | ---: |
| F446RE | 24,868 | 38,560 | 4,096 | 88,416 | 632 |
| H743ZI | 25,844 | 71,328 | 4,096 | 448,864 | 616 |
| RP2040 | 8,488 | 21,920 | 4,096 | 236,128 | 416 |

Static RAM includes a 384-byte event ring and 5,120 bytes for output and errors.
It also includes a 32 KiB slab on the F4 or a 64 KiB slab on the H7.
The H7 example uses only the 512 KiB AXI SRAM bank. Other banks have different addresses.
The Pico uses a 16 KiB slab and leaves both 4 KiB scratch banks outside the application budget.
Its flash total includes 256 bytes for the second boot stage.
The emulator runs that stage with memory in place of the SPI registers.
It checks the [jump to the vector table](https://github.com/raspberrypi/pico-sdk/blob/2.1.1/src/rp2040/boot_stage2/asminclude/boot2_helpers/exit_from_boot2.S) at `0x10000100`. Physical flash startup remains unverified.
The stack measurements cover these inputs. The examples leave interrupts disabled and never configure the serial ports.

Check the ST [F446RE memory layout](https://github.com/STMicroelectronics/STM32CubeF4/blob/master/Projects/STM32446E-Nucleo/Examples/UART/UART_Printf/STM32CubeIDE/STM32F446RETX_FLASH.ld) and [H743 memory map](https://github.com/STMicroelectronics/cmsis-device-h7/blob/master/Include/stm32h743xx.h).
Compare `vectors.S` with the [F446 vectors](https://github.com/STMicroelectronics/cmsis-device-f4/blob/master/Source/Templates/gcc/startup_stm32f446xx.s) or [H743 vectors](https://github.com/STMicroelectronics/cmsis-device-h7/blob/master/Source/Templates/gcc/startup_stm32h743xx.s).

### Describe a controller in the board file

Here is a schema example for a classic CAN controller at 500,000 bits per second. The pin numbers are test values.
Select pins that match the board schematic and check that another port does not own them.

```toml
[ports.bus]
kind = "can"
tx = 1
rx = 2
bitrate = 500000
```

| Port kind | Required fields besides `kind` | Optional settings |
| --- | --- | --- |
| `can` | `tx`, `rx`, `bitrate` | None |
| `can_fd` | `tx`, `rx`, `bitrate`, `data_bitrate` | None |
| `usb_device`, `usb_host`, `usb_serial_jtag` | None | None |
| `uart` | `tx`, `rx` | `baud` |
| `rs485` | `tx`, `rx`, `de`, `baud` | None |
| `i2c` | `sda`, `scl` | `freq_hz` |
| `spi` | `sck`, `mosi`, `miso` | `cs`, `freq_hz` |
| `adc`, `dac` | `pin` | None |
| `pwm` | `pin`, `freq_hz` | None |

The editor shows port names, declared signals and rates. The compiler rejects overlapping GPIO assignments.
On ESP chips, declaring `usb_serial_jtag` reserves the fixed data pins. On RP2040, only one port can claim the USB controller.
These declarations describe resources. The packet example runs independently of physical I/O.

## 3. Follow a full queue and a USB address change

Run the same input through both execution paths.

```bash
target/debug/prpl run --vm examples/embedded_mcu/peripheral_loop/main.prpl
target/debug/prpl run examples/embedded_mcu/peripheral_loop/main.prpl
```

```text
CAN RX full at 1040 us
CAN TX accepted=true time=1000 us overruns=1
USB address=0->37 read=18 reset=0
```

Three CAN packets arrive 20 microseconds apart. The receive queue holds two.
It refuses the third packet and increments its overrun counter. The program takes the oldest packet and places it in the transmit queue.
The timestamp stays at 1000. Acceptance here means a queue has room. A physical bus still needs a controller and driver.

USB endpoint zero handles setup requests. The example asks for address 37 and keeps address zero until the host acknowledges the status packet.
The host then reads 18 bytes in packets of 8, 8 and 2. A bus reset clears the address.
This replay exercises transfer state. To enumerate a real device, supply a USB controller, descriptors and a class driver.

### Give commands and notifications separate USB endpoints

Imagine a sensor with two jobs. It accepts commands and sends replies on interface 0.
It sends new readings on interface 1. Each interface needs its own addresses for moving data.
This example checks a proposed configuration before the driver touches the USB controller.

```bash
target/debug/prpl run --vm examples/embedded_mcu/usb_composite/main.prpl
target/debug/prpl run examples/embedded_mcu/usb_composite/main.prpl
```

```text
USB conflict rejected=true interfaces=2
commands OUT=1 IN=129 interface=0
events IN=130 interface=1 interval=10ms
```

The host sends commands to endpoint 1. It reads replies from the same endpoint number in the opposite direction.
Setting the direction bit adds 128 to the address. That makes 1 and 129 distinct.

The example first assigns address 129 to notifications too. `usb_routes` rejects the whole configuration.
Changing that address to 130 gives notifications their own endpoint. The host can poll it every ten milliseconds.
Use `usb_route(table, 130)` to find the owner and packet limit.

This parser expects full-speed interfaces in numerical order at alternate setting zero.
It accepts standard configuration, interface and bulk or interrupt endpoint descriptors.
It rejects extra class descriptors and alternate settings. A physical controller must also support the chosen endpoints.

### Send a USB sensor reading only when it is due

A USB human interface device (HID) can send the host a short message called an input report.
In this example, the first byte identifies the report and the second holds the sensor reading.
The host polls the device. It asks for another copy every eight milliseconds even if the reading stays the same.

```bash
target/debug/prpl run --vm examples/embedded_mcu/hid_input/main.prpl
target/debug/prpl run examples/embedded_mcu/hid_input/main.prpl
```

```text
HID id=7 idle=8ms first=true quiet=false
busy=true retry=true value=43
```

| Time | Input | What the simulated endpoint does |
| --- | --- | --- |
| 0 ms | 42 | Sends the first reading after the host sets the idle interval. |
| 7 ms | 42 | Skips the duplicate. The interval has one millisecond left. |
| 8 ms | 42 | Tries to send. The endpoint is busy, so the report stays due. |
| 9 ms | 42 | Retries successfully. The timer starts again. |
| 10 ms | 43 | Sends the change immediately. |

`hid_input` takes the interface number, report ID, payload length, endpoint packet limit, idle rate and initial time in milliseconds.
The idle rate counts four-millisecond units. Zero suppresses duplicates indefinitely.
Use report ID zero for a format without an ID byte. Include the ID byte in the data passed to `hid_poll` for any other ID.
Keep the returned state after each poll, including a failed send.

This example models absolute readings that fit in one full-speed packet. A real device also needs matching descriptors, a configured controller and a host.
See [USB HID 1.11, sections 7.2.3 and 7.2.4](https://www.usb.org/sites/default/files/hid1_11.pdf#page=62) for the idle requests.

### Read a sensor and identify an external CAN controller

The register example uses two simulated devices. Run it from the checkout.

```bash
target/debug/prpl run --vm examples/embedded_mcu/register_probe/main.prpl
target/debug/prpl run examples/embedded_mcu/register_probe/main.prpl
```

```text
I2C refused=true sample=300
SPI header=62,20 device=1 revision=2 matched=true
```

The sensor refuses I²C address 73. At address 72 the program writes register number 1.
It sends another start without releasing the bus, then reads bytes 1 and 44.
The sensor sends its high byte first, so the sample is `1 * 256 + 44`.

The second device models an MCP2518FD. The program selects SPI mode 0 and sends the two command bytes 62 and 20.
It clocks out four response bytes. The first is 18, the value the example chose for this simulated revision.
Change the expected value to 19 in `mcp2518fd_probe` and the match becomes false.
An identity check alone cannot show whether a CAN frame reached another device.

To supply a board driver, replace the simulated functions in `register_probe/main.prpl`.
The library calls the driver once per bus operation. Keep a single deadline for the transaction.
Return a byte for each read or exchange and zero for other successful operations.
Use −1 for refusal, −2 for timeout, −3 for lost arbitration and −4 for other failures.
Check `status` before using the bytes. A failed transfer can leave a partial response.
Check `cleanup` separately to see whether releasing the bus also failed.

### Turn a voltage reading into a pulse

An analog-to-digital converter (ADC) gives you a count. Pulse-width modulation (PWM) controls how much of each period a signal stays high.
The following example connects the two with a simulated timer.

```bash
target/debug/prpl run --vm examples/embedded_mcu/signal_loop/main.prpl
target/debug/prpl run examples/embedded_mcu/signal_loop/main.prpl
```

```text
ADC raw=1024 microvolts=819200
PWM period=1000 high=256 low=744 ticks
```

1. Channel 2 returns 1024. The example maps counts 0 through 4000 to 0 through 3,200,000 microvolts. The reading is 25.6% of that span.
2. With a 1 MHz clock, a 1 kHz output takes 1000 ticks per period. The timer holds the output high for 256 ticks. The library rejects rates or duty cycles it cannot represent exactly.
3. The first rising edge occurs 100 ticks before the 32-bit counter wraps. The falling edge appears at tick 156. The next rising edge appears at tick 900. The measured high and low intervals add up to 1000.

Try changing the raw count to 2000. Expect 500 ticks high and 500 low.
The capture routine needs three distinct edges. A constant output at either end of the range has no pulse to measure.

For digital pins, `gpio_read` checks whether a pull resistor is available before calling the driver.
`gpio_write` converts a logical state into a physical level. Run `target/debug/prpl test --vm runtime/embedded/signals_test.prpl` to follow an active-low output through a virtual wire and back to the input.
The same tests follow a rotary encoder in both directions. If both input bits change at once, `encoder_step` reports a missed transition because it cannot infer the direction.

### Deliver an interrupt to the main loop

The generated C header includes a small queue for a board driver. Use one queue per interrupt source.
Give `prpl_irq_init` a fixed array of events and two functions.
The first blocks the interrupt. The second restores its previous state.
The board must provide the memory barriers and any cross-core exclusion. Keep one foreground owner and one producer that cannot interrupt itself.

1. Call `prpl_irq_subscribe` in the main loop. A nonzero return value identifies this subscription.
2. Save that value when enabling the interrupt. The handler calls `prpl_irq_post` with that value, the tick and the captured data.
3. Call `prpl_irq_dispatch` in the main loop to deliver one event after leaving the critical section. Check `prpl_irq_dropped` for overruns.
4. Call `prpl_irq_cancel` from the foreground to discard pending events. The old subscription cannot send events to its replacement.

Keep the PRPL runtime in the foreground. The queue tests use a simulated interrupt guard. Real interrupt latency still needs a board measurement.

The local cross-platform check compares the replay output on ARM, RV32 and RV64 with the VM output.
It runs Linux programs in QEMU user mode. It also links separate freestanding sensor programs for Cortex-M4 and RV32.
Neither check boots the board.

## 4. Change the sampling interval over a virtual serial port

The UART console accepts a binary command and replies with the current interval.
On a POSIX host with Python 3, a C compiler and Zig, run the private terminal test from the checkout.

```bash
python3 -B tests/hooks/test_embedded_uart.py target/debug/prpl
target/debug/prpl test runtime/embedded/telemetry_test.prpl
```

The test builds a C61 object and runs the generated C with the host adapter in `examples/embedded_mcu/uart_console`.
It creates a pair of virtual terminals. It leaves attached devices alone.
The interval starts at 1000 milliseconds. The adapter holds it in memory between commands.

The console calls `with_port` to borrow a UART slot for one command.
Keep one slot per device and serialize callers. A second claim during the callback fails.
When the callback finishes, a deferred release invalidates every copy of its handle.
If you keep a copy by mistake, `port_transfer` returns `null` before calling the driver.
The driver still owns interrupt shutdown and physical cleanup.

Run the handle tests to see an early return, a driver fault and a successful retry.

```bash
target/debug/prpl test --vm runtime/embedded/handles_test.prpl
target/debug/prpl test runtime/embedded/handles_test.prpl
```

| Bytes in hexadecimal | Meaning |
| --- | --- |
| `7e 01 00 ff` | Read the current interval. |
| `7e 03 01 00 01 fb` | Set the interval to 256 milliseconds. The low byte comes first. |
| `7e 04 81 00 00 01 7a` | Reply with status zero and the new interval of 256 milliseconds. |

After the marker `7e`, each frame carries a one-byte payload length, the payload and a check byte.
The sum of all bytes after the marker must be divisible by 256.
The console accepts 10 through 60000 milliseconds. A bad checksum or a timeout leaves the previous interval in effect.
The host waits up to 250 milliseconds for the whole command once input begins.

For sample data, `telemetry_frame` packs a boot identifier, a sequence number and a sample.
Call `stream_detach` when the port closes. Pass each decoded frame to `stream_read` and keep its returned cursor.
A matching boot identifier continues the sequence after reconnecting. A new boot identifier starts a fresh count.
The replay checks a gap across sequence rollover and excludes duplicate and corrupt readings.
It uses synthetic samples. A physical sensor and a fresh identifier at each boot remain the driver's responsibility.

### Replay a disconnect and a reset

Start with the [embedded replay workspace](../../examples/README.md#embedded-replay).
Read `examples/embedded_mcu/telemetry_replay/main.prpl` beside the output.
The empty row disconnects the receiver. The sensor keeps its boot number.
After sequence 65,535 the receiver expects zero. It sees one, so it counts one missing reading.

The filter keeps three quarters of its previous value and adds one quarter of the new reading.
It rounds down. The first reading after a restart replaces the old value.

| Input | Filtered readings in order | Missing readings |
|---|---|---|
| Damaged frame | 1000, 1050, 987, 840, 1700 | 2 |
| Repaired frame | 1000, 1050, 987, 965, 823, 1700 | 1 |

The repair restores the 900 sample. The next output becomes 965 because the filter kept part of 987.
Both runs end at 1700 when the boot number changes from 11 to 12.

**Host simulation.** The script checks each value against an independent Python calculation.
It times the generated C function on Linux. It checks the repaired program in the VM and a native executable.

**Linked code.** The ESP32-C61 preset produces a RISC-V object. Zig links it at generic addresses with compiler support routines.
With pyelftools 0.32 and Unicorn 2.1.4 installed, execute it twice with the same simulated RAM.

```sh
python3 -B examples/embedded_mcu/telemetry_replay/replay.py --emulate
```

Each run used 38,520 slab bytes at exit. This reading excludes the simulated stack.
The executable has no board startup or pin configuration. Never flash it.

### Replay a physical ESP32-C61 capture

The UART console ran on an ESP32-C61-DevKitC-1 v2.0 with 8 MiB of flash.
Its boot banner reported 2 MiB of PSRAM. A Linux receiver collected 6,000 readings on one boot
and 70,000 on another at 115,200 baud. Each reading contains board uptime in milliseconds.
Each has a matching health frame with the boot number, sequence, deadline count and free memory.
The longer run crossed the 16-bit sequence wrap with no gaps. The receiver measured 4,000.03 bytes/s.

[Download the two captures, summary and firmware manifest](../../site/benchmarks.html#c61-uart).
To verify them offline, run these commands from the PRPL source checkout.

```sh
cargo build --locked -p prpl-cli
python3 -B scripts/c61_results.py
uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_c61_filter.py target/debug/prpl
```

The second command checks the firmware identity, decodes the wire bytes and verifies the timestamps.
Look for two different `boot` numbers, zero `sequence_gaps` and zero `missed_in_window`.
The third command runs the same filter as the simulated example in batches of up to 256 readings.
It compares every filtered value with an independent host calculation.
The input came from the board timer. The filtering ran in an RV32 model.

To reproduce the SDK link, follow `runtime/esp32c61/README.md` in the checkout.
Compare the linked ELF and each programmed region with the firmware manifest before using
the timing data. A different image needs a new board run. Opening the serial port can reset the board.

### Recover a reading after the serial buffer fills

Direct memory access (DMA) lets a peripheral move bytes into memory while the CPU does other work.
A circular buffer starts writing at the beginning again when it reaches the end.
Without a byte counter, a full turn can look like no new input.

Run the serial capture example with a simulated four-byte buffer.

```bash
target/debug/prpl run --vm examples/embedded_mcu/serial_capture/main.prpl
target/debug/prpl run examples/embedded_mcu/serial_capture/main.prpl
```

```text
UART lost=2 discarded=2 idle=true sample=7
SPI short=1 reply=130,7 received=1,0
```

1. The parser holds two bytes from an incomplete message. Six more bytes arrive. Only the last four fit, so the ring loses two.
2. The parser discards the old fragment before it reads the four remaining bytes. Their checksum passes and the sample is 7.
3. The sender has been quiet for two milliseconds. The receiver reports idle once it has handed over the entire burst.
4. An SPI controller requests the sample but stops one byte early. It selects the target again and receives the complete reply, 130 and 7.

For your own input, call `uart_dma_open` once after starting the counter.
Pass `uart_dma_poll` a stable snapshot that includes the next write position, total byte count and timestamps.
Keep the returned cursor. If `cursor.gap` is true, finish earlier messages and discard any incomplete one before polling again.
If the driver resets its counter, open a new cursor.

An I²C target handles addresses differently. At address 72 it receives on wire byte 144 and transmits on 145.
When data needs more time, `i2c_target_address` can request a brief clock hold.
The driver must release the clock at the deadline even if your program stops polling.
Run `target/debug/prpl test --vm runtime/embedded/targets_test.prpl` to follow the timeout and the next request.

### Transfer a buffer between the CPU and a device

The generated C header gives the board driver a way to track buffer ownership.
Use one foreground owner. Queue interrupt notifications for that owner.

1. Call `prpl_dma_init` once with an exclusive buffer and the driver's cache and stop functions.
2. Call `prpl_dma_acquire` with the transfer length and direction. Only start the hardware if the returned token is nonzero.
3. Call `prpl_dma_release` with that token. Pass true to cancel, including after a failed start.
4. If release fails, keep the buffer reserved and retry with the same token. Wait until `prpl_dma_cpu` returns the pointer before accessing it.

The driver checks alignment and memory visibility. It must confirm that the device has stopped before restoring CPU access.
The host test models separate CPU and device copies. A physical cache still needs a board-specific test.

### Check a microphone signal and a display pattern

Run the stream test from the [embedded replay workspace](../../examples/README.md#embedded-replay).

```sh
python3 -B tests/hooks/test_embedded_streams.py "$(command -v prpl)"
```

A pulse density microphone represents louder positive samples with more one bits.
`pdm_sample` combines groups of 8 to 256 bits, in multiples of eight, into signed samples.
Choose the bit order your device uses. Start with zero carry.
Save the returned carry for the next group. If the read or output fails, retry with the previous carry.
The test compares 1,024 samples of a synthetic tone with a separate weighted sum.

`display_parallel` reads two bytes per pixel, low byte first, and sends the high byte first.
The test draws two rows of four colors. The source has room for six pixels per row.
The two unused positions must never reach the display. The test checks each bus word and retries interrupted writes.
Both tests use host callbacks. Physical microphone timing and panel wiring remain untested.

### Write flash pages and read card sectors

A flash chip programs data one page at a time. A memory card reads a sector at a time.
Your application may need just a few bytes on either side of a boundary.

Run this Linux example with Python 3, Zig and GCC with address and undefined behavior sanitizers.
The host driver keeps the entire example in memory. It never opens a drive.

```bash
python3 -B tests/hooks/test_embedded_media.py target/debug/prpl -v
```

| Request | What the driver does |
| --- | --- |
| Write 258 bytes starting at byte 255 | Check three 256-byte flash pages. Program 1 byte, then 256, then 1. |
| Protect the last page before the check | Return `Protected` with zero completed bytes. All three pages stay unchanged. |
| Protect the last page after the check | Return `Protected` with 257 confirmed bytes. The last byte stays unchanged. |
| Read 514 bytes starting at byte 511 | Read three 512-byte sectors. Copy 1 byte, then 512, then 1. |
| Fail the second sector read | Keep the first byte. Leave the rest of the destination buffer unchanged. |

Set `MediaSpan.unit_bytes` and `units` from the actual driver. The sizes above belong to the example.
`start` counts bytes from the reserved region, and `buffer_bytes` describes the separate application buffer.
Pass the span and a driver function to `qspi_program` or `sdmmc_read`.

The function receives an operation, page or sector number, offset within that unit, byte count and buffer offset.
It returns the confirmed byte count or a negative error. Flash writes need erased storage.
After a failed write, inspect the affected page before deciding how to continue.

### Recover settings after an interrupted write

The restart example keeps two copies of a sampling interval. Each copy occupies its own erase unit.
The program writes the replacement to the older slot, reads it back and writes the commit marker last.
If the write stops midway, the current slot still holds the previous interval.

From a Linux checkout with Python 3, Zig and a C compiler, run the private fixture.

```bash
python3 -B tests/hooks/test_embedded_restart.py target/debug/prpl -v
```

The fixture runs the generated C on the host with 16 and 32 KiB of slab storage.
It starts a new process after each interruption. It checks all 49 boundaries of the first write and both replacement directions.
An interrupted first write leaves the setting empty until commit.

For replacement, the initial interval is 250 milliseconds.
Before commit, the reader still finds 250 milliseconds. After commit, it finds 125. A later write sets 500.
The fixture uses an unnamed temporary file and refuses a named file.

`nv_store` returns the verified history. Read `current` and `previous` from that result after a successful update.
If the status is `Uncertain`, use `nv_load` before retrying. The write may already have reached storage.

The watchdog test deliberately stalls a child process. The parent records a watchdog restart only after observing the timer signal.
A separate test requests 20 milliseconds of sleep and checks the elapsed time and retained value.
The tests inject a brownout code. They leave attached hardware alone.

## 5. Check a vector calculation and inspect its shader

Open `examples/13_gpu_kernel.prpl`. The `@gpu` function scales each number in a list and adds it to the corresponding number in a second list.
This operation is called SAXPY. You can check it on a CPU one element at a time.

For the first element, double 1 and add 10 to get 12. For the last, double 4 and add 40 to get 48.
Use Level 3 to enable the GPU annotation. Compare your calculation with the VM result and the native run.

```bash
target/debug/prpl run --vm --level 3 examples/13_gpu_kernel.prpl
target/debug/prpl run --level 3 examples/13_gpu_kernel.prpl
```

Both print `gpu_saxpy=[12.0, 24.0, 36.0, 48.0]`. The numbers alone cannot tell you which processor ran the operation.
To inspect what a WebGPU implementation would receive, compile the same file to shader source.

```bash
target/debug/prpl build --level 3 --backend gpu examples/13_gpu_kernel.prpl -o target/scale.wgsl
```

Open `target/scale.wgsl`. Binding 0 holds the multiplier, binding 1 reads the input list and binding 2 updates the second list.
The shader groups 64 invocations together. Its length check prevents invocations beyond the shorter list from accessing either buffer.
This command writes shader code without launching it.

### Compare the three shader formats

The backend can also produce a binary module for Vulkan and assembly for the NVIDIA toolchain.
The same input and output buffers have different argument positions in each format.

```bash
target/debug/prpl build --level 3 --backend gpu examples/13_gpu_kernel.prpl -o target/scale.spv
target/debug/prpl build --level 3 --backend gpu --arch sm_80 examples/13_gpu_kernel.prpl -o target/scale.ptx
head -n 6 target/scale.ptx
```

| File | How the shader gets its inputs |
| --- | --- |
| `scale.wgsl` | Bind the 32-bit float multiplier, then the input and output buffers. The shader reads their lengths. |
| `scale.spv` | Bind the two buffers in order. Pass the count and multiplier as two 32-bit push constants. |
| `scale.ptx` | Pass the unsigned 32-bit count, a 32-bit float multiplier and two 64-bit addresses. |
| `scale.hip` | Pass the same four arguments in that order. Use the symbol printed by the compiler. |

The PTX header lists version 8.0, target `sm_80` and 64-bit addresses.
Without an architecture flag the default stays at PTX 7.0 for `sm_52`. Unknown targets stop the build.
Use the [NVIDIA PTX reference](https://docs.nvidia.com/cuda/archive/12.6.3/parallel-thread-execution/index.html) to read the entry parameters and thread dimensions.

### Build a kernel for AMD

HIP is a C++ interface for GPU programs. PRPL emits the part that runs on a device.
Use [Clang with HIP support](https://clang.llvm.org/docs/HIPSupport.html) and LLD to compile that source for one AMD architecture.
The following commands use LLVM 18 tools on your path. They need no attached GPU.

```bash
target/debug/prpl build --level 3 --backend gpu examples/13_gpu_kernel.prpl -o target/scale.hip
clang++ -x hip --offload-arch=gfx90a --offload-device-only --no-gpu-bundle-output \
    -nogpuinc -nogpulib -O2 target/scale.hip -o target/scale.hsaco
llvm-readobj --file-headers --notes target/scale.hsaco
```

Look for `amdgcn-amd-amdhsa--gfx90a` and the symbol `prpl_saxpy.kd`.
The arguments start at bytes 0, 4, 8 and 16. The last address ends at byte 24.
Try `gfx9999` to see Clang reject the architecture. Replace it with `gfx1100` and check the new target.
These commands produce a code object. Running it requires a compatible device, a runtime and a host launcher.

### Check a partial group

With 65 elements, launch two groups of 64. Only the first invocation of the second group should write a value.
To check that boundary, run the browser test on a Linux checkout with Chrome and the web dependencies installed.

```bash
node web/test_gpu_kernels.mjs target/debug/prpl
```

This test explicitly requests a software [WebGPU adapter](https://www.w3.org/TR/webgpu/).
It prints the adapter identity, checks the input after dispatch and compares every element of the output.
It also checks an extra 64 values following the output. They must all stay at −711.
On the development machine, Google SwiftShader ran the shaders. The test makes no claim about physical GPU speed.

### Check binary32 math

Suppose your input holds squared distances. Each output should contain the corresponding distance.
For example, the square root of 9 is 3. Use `math.sqrt_f32(x[i])` to calculate one distance per invocation.
The suffix selects 32-bit precision. Removing it asks for 64-bit precision, which this shader cannot provide.

From the checkout, compile the example and compare the results in Chromium.

```bash
target/debug/prpl build --level 3 --backend gpu tests/language/math/webgpu2.prpl -o target/distances.wgsl
node web/test_webgpu_math.mjs target/debug/prpl
```

Open `target/distances_map_sqrt.wgsl`. The entry point `map_sqrt` reads one input word and writes one result word.
Each word holds the bits of one binary32 number. This preserves very small values and the sign of zero.
The shader reads no element beyond the shorter buffer.

The test requests a software adapter and checks 8,193 results per operation. It also checks 64 untouched words after each buffer.
Look for `sqrt binary32 8193 passed including 10 frozen cases` in the output.
The other seven methods cover absolute value, copying a sign, four rounding rules and stepping toward another value.
Use `abs_f32`, `copysign_f32`, `floor_f32`, `ceil_f32`, `trunc_f32`, `round_even_f32` and `nextafter_f32`.
For the two-input methods, `x[i]` supplies the first operand. The old value of `y[i]` supplies the second.

### Check native Vulkan dispatch

Use the Linux checkout with Docker and the local toolchain image.
The first check runs the compiled kernels and tests cancellation. The second runs PRPL programs through `gpu.dispatch`.

```bash
cargo test --locked -p prpl-backend-gpu --test gpu_spirv_ptx -- --nocapture
python3 -B tests/hooks/test_vulkan_dispatch.py target/debug/prpl -v
```

The test links the optional C adapter in `runtime/vulkan`. The device name starts with `llvmpipe` on this software driver.
Three binary32 inputs and three initial outputs need 24 bytes of uploads. The three results need 12 bytes of readback.
One test removes driver access. The explicit request fails before publishing an output. Restoring access returns 12, 24 and 36.

### Find out where a kernel ran

Use `gpu.dispatch` when you need the provider and the reason for a fallback.
Run the same input through both host engines.

```bash
target/debug/prpl run --level 3 --vm tests/language/gpu_dispatch.prpl
target/debug/prpl run --level 3 tests/language/gpu_dispatch.prpl
```

```prpl
use `std/gpu`

@gpu
@allow_mutation(`update one output element`)
fn scale(i: int, a: float, x: float[], mut y: float[]) {
    y[i] = a * x[i] + y[i]
}

let x = [1.0, 2.0, 3.0]
@allow_mutation(`store the output`)
let mut y = [10.0, 20.0, 30.0]
let dispatch = gpu.dispatch(`auto`, scale, 3, 2.0, x, y)
print(dispatch.requested, dispatch.provider, dispatch.count, dispatch.reason)
print(y)
```

```text
auto cpu 3 no device runtime linked
[12.0, 24.0, 36.0]
```

The request was automatic. The CPU ran three iterations because this runtime has no linked device provider.
The result contains no GPU timing. A machine with a graphics card can still produce this result.
Replace `auto` with `cpu` to select the host directly. The reason is then empty.
Requesting `cuda`, `hip`, `webgpu` or `vulkan` explicitly produces F002 in this build before the kernel runs.

### Try the CUDA loader on Linux

The optional C11 loader needs glibc and an NVIDIA driver that exports the [CUDA Driver API](https://docs.nvidia.com/cuda/cuda-driver-api/).
It checks for driver API version 11.0 or later and compute capability 5.2 or higher on device zero.
This path has passed tests with a simulated driver. Physical execution still needs verification.

Use the floating-point example above. Change the provider to `cuda` and print the transfer counts after the result.
From the repository root, build and run the example in a temporary directory.

```bash
work=$(mktemp -d)
sed 's/`auto`/`cuda`/' tests/language/gpu_dispatch.prpl > "$work/scale.prpl"
echo 'print(dispatch.driver, dispatch.upload_bytes, dispatch.download_bytes, dispatch.event_ms)' >> "$work/scale.prpl"
target/debug/prpl build --level 3 --emit-c "$work/scale.prpl" -o "$work/scale.c"
cc -std=c11 -O2 -DPRPL_ENABLE_CUDA "$work/scale.c" -lm -pthread -ldl -o "$work/scale"
"$work/scale"
```

The program stages two separate arrays as 32-bit floats. Three pairs use 24 upload bytes.
The loader launches one group of 64 threads. Only three lanes write results.
After synchronization, it downloads 12 bytes and replaces the first three values of `y`.
Check for `[12.0, 24.0, 36.0]`. Compare `event_ms` around the launch with `wall_ms` including staging, transfers and cleanup.

An unavailable driver stops the program with F002. Explicit selection never retries a failed kernel on the CPU.
Choose `cpu` to run the original host calculation. In this build `auto` keeps execution on the CPU.

### Split seven elements between two workers

Run this example from the repository root with Rust and Cargo.
It calls the Rust scheduling API in `prpl_backend_gpu::group`. The two workers are host threads.
The PRPL `gpu.run` call above still selects one provider.

```sh
cargo run --quiet --locked -p prpl-backend-gpu --example group
```

Open `crates/prpl-backend-gpu/examples/group.rs`. The first call selects workers 0 and 2.
Only 0 and 1 exist. The example checks that all seven outputs still contain the initial value.
The next call selects 0 and 1. Each worker doubles its input and adds the corresponding value from the second array.

```text
Discarded(Missing(Ordinal(Cpu, 2)))
Reserved(Device(Cpu, 0), Window { units: 4, input: 32, output: 16, scratch: 0, staging: 48 })
Reserved(Device(Cpu, 1), Window { units: 3, input: 24, output: 12, scratch: 0, staging: 36 })
Submitted(Device(Cpu, 0), 0..4)
Submitted(Device(Cpu, 1), 4..7)
Completed(Device(Cpu, 1), 4..7, 12)
Completed(Device(Cpu, 0), 0..4, 16)
Committed(28)
[1.0, 4.0, 9.0, 16.0, 25.0, 36.0, 49.0]
[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]
```

Worker 0 owns indices 0 through 3. Worker 1 owns indices 4 through 6.
The reservation counts bytes for each array, temporary calculations and transfers. Each output occupies four bytes.
The coordinator collects worker 1 first. It places those twelve bytes after the sixteen bytes belonging to worker 0.
Only `Committed(28)` makes the result visible. The example then takes square roots on the CPU.

Try lowering `staging` from 48 to 24. Each element needs twelve transfer bytes.
Each worker can now send at most two elements before waiting for completion.
The result stays in input order. Below twelve bytes the first reservation fails.
