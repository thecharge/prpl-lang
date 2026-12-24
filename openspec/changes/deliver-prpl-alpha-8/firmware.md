# Board program and firmware checks

Run `python3 -B tests/hooks/test_mcu_presets.py target/debug/prpl`.
Each test uses the [matching preset](../../../boards) and a [complete program](../../../examples/embedded_mcu).
The [test](../../../tests/hooks/test_mcu_presets.py) compares independent expected values, VM output and host execution of the generated freestanding code.
It also checks each target object's machine number. These are object section sizes before link placement.

| MCU | Output | Text, data and BSS in bytes |
| --- | --- | --- |
| ESP32-C3 | Temperature 245, millivolts 3312, checksum 61021 | 3318, 8, 21904 |
| ESP32-C6 | Last packet 6, three missing across wrap | 25921, 8, 38552 |
| CH32V003 | Duty sum 5500 | 3760, 8, 1222 |
| CH32V307 | Cursor 3, oldest through newest 8, 9, 10, 11 | 25603, 8, 38544 |
| STM32F4 | Filtered sample 153 | 20219, 8, 38546 |
| STM32H7 | Filter sum 797 | 21248, 8, 71314 |
| RP2040 | Position 510, last output 184 | 3796, 8, 21910 |

The filter clamps negative and excessive input at 0 and 255.
PWM checks include a negative step, zero denominator and overrun. They returned 0, 0 and 1000.
The previous PWM function could return a negative value. The old filter accepted out-of-range values.

## CH32V003 link and reset

Follow the [walkthrough](../../../docs/guides/gpu-and-embedded.md) for the Zig 0.14.0 build and overflow repair.
The [link driver](../../../scripts/link_ch32v.py) reads the [board](../../../boards/ch32v003_evt.toml) and generates a [linker script](../../../runtime/c11/ch32v.ld.in).
The [reset code](../../../runtime/c11/ch32v.S) uses WCH's [flash and RAM regions](https://github.com/openwch/ch32v003/blob/main/EVT/EXAM/SRC/Ld/Link.ld) and [interrupt slots](https://github.com/openwch/ch32v003/blob/main/EVT/EXAM/SRC/Startup/startup_ch32v00x.S).
The initial PWM object used 6550 bytes of BSS before reducing the buffers.
The linked RV32EC ELF uses 9716 flash bytes, 1240 static RAM bytes including alignment and a 768-byte stack reserve.
The RAM headroom is 40 bytes. Static RAM includes all 1024 slab bytes, 48 telemetry bytes and two 64-byte output buffers.
The test image SHA-256 is `756a9f7cd9f13641955359ebcf0e1f274863f497b4ae7fab56947ed11cab830e`.

The [reset test](../../../tests/hooks/test_pwm_firmware.py) checks 39 vector words, corrupts three slots separately and rejects each mutation.
A slab of 1152 bytes failed before linking. All four prior artifacts survived unchanged. The smaller build then succeeded.
Changing only the final stack reservation to 896 bytes tripped the linker assertion. Restoring 768 bytes recovered the expected output.

The [board tests](../../../crates/prpl-cli/tests/embedded_boards.rs) exercised exact capacity, one-byte RAM and flash overruns, and an oversized UART driver.
Both previous outputs survived rejected object builds. The [preset checks](../../../tests/hooks/test_mcu_presets.py) compare header counts to GNU size.
The PWM object needed 3760 text bytes, eight initialized bytes and 1222 zeroed bytes.
Budgeting counts initialized bytes in both regions, so input totals were 3768 flash bytes and 1230 static RAM bytes.
The final map still controls fit after adding reset code, alignment and helpers.
The rebuilt ELF matched the first image byte for byte and contained no unresolved symbols.
The [Unicorn](https://www.unicorn-engine.org/docs/tutorial.html) 2.1.4 RV32 emulator started at zero with RAM filled with 0xA5.
It executed reset, copied data, cleared BSS and returned success with the expected checksum and two telemetry records.
The deepest stack pointer used 280 bytes during this execution. This observation covers one polling path.
The CPU emulator does not model the board peripherals or enforce every RV32E hardware restriction.
Clock setup, hardware interrupts, pin output, physical reset and serial capture remain unverified.

## Processor guides

The [guide generator](../../../scripts/mcu_guides.py) consumes the compiler board report, source, object sections and checked output.
Run `python3 -B tests/hooks/test_mcu_presets.py target/debug/prpl --write-guides` to refresh after a reviewed change.
Without that flag the test compares each guide against fresh builds. Missing or extra pages fail the test.
All eight processors have [individual walkthroughs](../../../docs/guides/gpu-and-embedded.md#build-a-complete-example).
The C61 guide uses a processor build with no board selection.
The object used 49528 text bytes, eight data bytes and 38544 BSS bytes.
Both VM and host C decoded CAN identifier 291 and length code nine.
They found USB request six and endpoint address 129 at offset nine. No device connection took place.

Three preset tests passed including two repaired boundary cases and closed pipes.
The board report previously panicked if the reader closed early. Both report modes now exit cleanly for a closed pipe.
Writing to a full device produced exit three. The next valid report succeeded.
All 15 board CLI tests and five option tests passed after correcting the local registry fixture's obsolete isolation name.
The RV32 firmware replay reproduced the digest, stack observation and checksum above.
All 81 indexed routes and 83 pages passed the browser navigation and width checks.

## Additional reset and link checks

Sections 20.14–15, 20.18–19, 20.22–23 and 20.26–27 use Linux compiler `9dad2d5c201f8f808062e88e3776c0a39284cb10ccb3cfcd05777fc1bb75ef4e`.
Rebuild using the [ring and Cortex-M instructions](../../../docs/guides/gpu-and-embedded.md#check-the-four-latest-samples).
Each ELF reserves 4096 stack bytes. Static RAM includes slab, 384 telemetry bytes and 4096/1024 output and error bytes.
Depth measures the example run only. Slack excludes the entire stack reserve.

| Board | Flash | Static | Slab | Slack | Depth | ELF SHA-256 |
|---|---:|---:|---:|---:|---:|---|
| CH32V307 | 32452 | 38560 | 32768 | 22880 | 656 | `6697d3f5876697fe51f8d0eea36003e6269951a7d18e2cdc839852c9ad4315c4` |
| F446RE | 24868 | 38560 | 32768 | 88416 | 632 | `24a7354391264948c859fcd30d574a0210c604e0a8d7bd9567288c4be14edd9c` |
| H743ZI | 25844 | 71328 | 65536 | 448864 | 616 | `59ab575a30bcefb85f7260fc1710d34346c14affeacb9b86d72edfdc62fb9db9` |
| Pico | 8488 | 21920 | 16384 | 236128 | 416 | `0c444ef63cc96fa48db6f99685f495e9d32eff0d8867dc5bdf8e9dd632645668` |

Five tests in `test_pwm_firmware.py` and four in `test_cortex_firmware.py` passed with Unicorn 2.1.4 and pyelftools 0.32.
The D8C handlers use a separate vector table at byte 64. Changing reserved entries or the preset memory split failed validation.
The ring reproduced `ch32v307_next=3 samples=8091011`. F4 produced 153 and H7 produced 797 using only the D1 application bank on H7.
Pico executed the 256-byte second stage with simulated SPI registers and reached `rp2040_measured=510 last_pwm=184`.
The Pico application uses 256 KiB below the two scratch banks.
An early flash assertion rejected exact fits during linker relaxation.
Final load regions and segment checks now admit exact fits and reject one additional byte.
All three preset tests, two fixed math tests and 16 board CLI tests passed.
Hardware reset, actual flash configuration and serial output remain open on every board.

## ESP32 loader handoff

Sections 20.2–3 and 20.6–7 used the same compiler, Zig 0.14.0 and esptool 5.1.0.
Repeat the [two RAM image builds](../../../docs/guides/gpu-and-embedded.md#run-the-esp32-images-in-ram).
Both reserve 65536 bytes for code and 196608 for data and stack inside a conservative application window.
The C3 address aliases never share physical bytes between those regions.
Both images reserve 4096 stack bytes, 384 telemetry bytes and 4096/1024 output and error bytes.
Flash counts the entire packaged application, excluding a separate loader or partition table.

| Chip | Flash | Code | Static including slab | Slab | Data slack | Observed stack | Image SHA-256 |
|---|---:|---:|---:|---:|---:|---:|---|
| C3 | 8160 | 7936 | 22040 | 16384 | 170472 | 304 | `3561c33dad23303984b6fa9a4665cc4eda355c1f6f35fccbfbd40ef68c174498` |
| C6 | 32320 | 31568 | 39216 | 32768 | 153296 | 752 | `7d41c5752f432c57dff8f032449e3bccd93023eb9e2f663d6a728960d84c175c` |

Both `test_esp_firmware.py` tests passed for both chips. The original image reader consumed the chip identifier two bytes too early.
The corrected check reads bytes 12–13. Changing either target to its peer now fails validation.
The harness loads the two packaged segments, checks dirty RAM initialization and observes masked interrupts at application entry.
All 32 trap jumps ran per board. Both images matched VM output, including C3 checksum 61021 and C6 missing count three.
Corrupt headers, payloads, vectors, checksums and digests failed. An oversized stack left prior artifacts unchanged.
Rebuilding with the original preset restored byte-identical images.
ROM boot, peripheral timing, watchdogs, physical reset and serial output remain untested. No port was opened.
