# Replay a serial sensor on Linux

Start in the directory containing `examples`, `tests` and `runtime`.
Install PRPL, Python 3.10 or later, GCC with AddressSanitizer and UndefinedBehaviorSanitizer, and Zig.
The recorded run used Zig 0.14.0.
These commands use synthetic bytes and a private terminal pair. They leave hardware untouched.

```sh
python3 -B examples/embedded_mcu/telemetry_replay/replay.py
python3 -B tests/hooks/test_embedded_uart.py "$(command -v prpl)"
python3 -B tests/hooks/test_embedded_streams.py "$(command -v prpl)"
```

Read the rows in `examples/embedded_mcu/telemetry_replay/main.prpl`.
The empty row disconnects the receiver. The next valid frame keeps its boot number.
One sequence number went missing during that gap. The later change from boot 11 to 12 resets the filter.

The sixth row ends with 226. Its bytes after the delimiter should add up to a multiple of 256.
The script changes that check byte to 225 in a temporary copy.
Check that the corrupt count falls from one to zero and accepted readings rise from five to six.
The remaining gap is genuine. The last reading stays at 1700 because the sensor restarted.

The script checks the VM and generated C output, then runs the repair in the VM and a native executable.
Host times include one full replay per sample after one warmup. The slab reading measures bytes used at exit.
The linked ELF uses generic addresses. Never flash this file.
With pyelftools 0.32 and Unicorn 2.1.4 installed, add `--emulate` to the first command for two RV32 runs.


The shared `filter.prpl` is part of this package. Keep it beside `main.prpl`.
The damaged stream above uses synthetic input. The separate ESP32-C61 measurements on the Performance page
use actual UART traffic. To replay those files, follow `runtime/esp32c61/README.md` in the PRPL source checkout.
