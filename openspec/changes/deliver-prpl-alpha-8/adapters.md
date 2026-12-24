# Portable peripheral adapters and callback dispatch

This local alpha.8 increment follows the [queue and interrupt checks](progress.md).
It uses the working tree on main at `058595f`. The package version still says alpha.7.
The objective is to exercise buses, signals and HID input without assuming any particular board pinout.
All input values and device responses here are synthetic. No physical device was opened, flashed or reset.

## Reproductions

| Task | Source | Check |
| --- | --- | --- |
| 5.11 | [Callback regression](../../../crates/prpl-cli/tests/cli_p1_e2e.rs) | A global `sample` made the GPIO callback fail with E005. Same-arity calls could select the wrong function. The local signature rejects wrong arity and text in place of an integer. The VM keeps caller parameters out of separate functions and their captures. A conflicting mutable global cannot change the call convention. Expected output is 5, 318, 101 and 16 on separate lines in the VM and both native memory engines. |
| 44.7–8, 45.50–51 | [Signals](../../../runtime/embedded/signals_test.prpl) | Reject unavailable pulls before invoking the driver. Compare both polarities on a virtual loopback. Recover timing across wrap. A two-bit encoder jump reports lost direction. Entire missed revolutions cannot be detected from two samples. |
| 44.14–17 | [Bus transactions](../../../runtime/embedded/bus_test.prpl) | Repeat START before reading. Preserve partial data and cleanup failures. Avoid STOP after arbitration loss. Loop back four SPI modes and recover from failed selection or exchange. The board adapter must enforce the deadline. |
| 44.18–19, 45.72 | [Analog signals](../../../runtime/embedded/analog_test.prpl) and [timer replay](../../../examples/embedded_mcu/signal_loop/main.prpl) | Interpolate between two references. Reject extrapolation and unrepresentable duty cycles. Count 1024 maps to 819200 microvolts and 256 ticks high. Count 2000 gives 500 ticks high and 500 low. |
| 45.68–69 | [External controller](../../../runtime/embedded/mcp2518fd_test.prpl) and [register replay](../../../examples/embedded_mcu/register_probe/main.prpl) | Read DEVID over simulated SPI. Reject incomplete transfers and failed release. The fixture returns 18. An expected byte of 19 produces a mismatch. Neither byte is a universal identification constant. |
| 45.70–71 | [HID idle](../../../runtime/embedded/hid_test.prpl) and [input replay](../../../examples/embedded_mcu/hid_input/main.prpl) | Check numbered and unnumbered absolute reports fitting one packet. Apply a rate change immediately with four milliseconds remaining, defer it with three and retry an unacknowledged transfer. Rate zero suppresses duplicate deliveries. |

See the [I²C protocol](https://docs.kernel.org/i2c/i2c-protocol.html),
and [SPI modes](https://docs.kernel.org/spi/spi-summary.html). The device checks use
[Microchip DS20006027B sections 3 and 4](https://ww1.microchip.com/downloads/en/DeviceDoc/External-CAN-FD-Controller-with-SPI-Interface-DS20006027B.pdf#page=23)
and [HID 1.11 sections 7.2.3 and 7.2.4](https://www.usb.org/sites/default/files/hid1_11.pdf#page=62).

## Repeat the checks

From the repository root, use the [walkthrough](../../../docs/guides/gpu-and-embedded.md) for individual inputs and results.

```bash
set -e
cargo build --locked -p prpl-cli
cargo fmt --all -- --check
cargo clippy --locked -p prpl-check -p prpl-pir -p prpl-config -p prpl-backend-c11 -p prpl-cli -p prpl-lsp -p prpl-vm --all-targets -- -D warnings
cargo test --locked -p prpl-check -p prpl-pir -p prpl-vm
cargo test --locked -p prpl-cli --test cli_p1_e2e --test embedded_boards --test module_bindings --test runtime_parity --test runtime_environment --test cli_options
export PRPL_NO_CACHE=1
for file in runtime/embedded/*.prpl; do target/debug/prpl check "$file"; done
for file in runtime/embedded/*_test.prpl; do
    target/debug/prpl test --vm "$file"
    target/debug/prpl test "$file"
done
bash scripts/verify_embedded_qemu.sh
```

The CLI regression checks the VM and native output. It runs the emitted freestanding C three times on a host.
It checks object headers for RP2040 and ESP32-C61. The QEMU script compares Linux user-mode output with the VM.
Separate freestanding sensor links check ARM Cortex-M4 and RV32. None of these runs boots an MCU.

| Example | SHA-256 of stdout | Slab bytes at return |
| --- | --- | ---: |
| register_probe | `30167c752526324f11562c84c88b0aace448087739bf7d93777fced501d3b25f` | 9080 |
| signal_loop | `8e0e23d748fc588f49f411217c949969b61a699389c2bc296644f9586f22c98a` | 2712 |
| hid_input | `08baa7ae4b4c50a7c9bb581d7be147841049f12a422f77ff10492858ed25b5dc` | 22008 |

The VM and native tree and slab runs produced the same bytes. A separate host run compiled each emitted C program
with GCC, `-O1 -fsanitize=address,undefined` and a 32768-byte slab. Each ran three times without a sanitizer diagnostic.
Usage at return stayed constant on all three invocations. These numbers exclude stack use and do not measure peak allocation.

## Local results

All 53 peripheral tests passed with both VM memory modes and native C11.
The three new examples built for both MCU targets.
All five programs matched the VM on ARM, RV32 and RV64 under QEMU user mode, giving 15 comparisons.
The compiler, PIR and VM suites passed, including the list-length shortcut regression.
Seven callback examples matched native output at level 2. All seven language book hook tests passed.

The private UART fixture and 14 candidate CLI checks passed.
Formatting, selected Clippy checks, documentation checks and the IDE bundle passed.
The site build had 594 files and no broken links. The standards checks found no ownership or complexity violations.

## Remaining checks

Confirm the board revision and module before assigning pins, selecting an SDK image or connecting a physical bus.
Keep 45.26 open for an external CAN controller and an independent bench check.
Keep 45.31 open for HID reports on a programmable device with a real host.
Hardware ownership, electrical timing, enumeration, USB descriptors for the device and long-running memory behavior still need separate evidence.
The callback reproduction covers direct, non-spread calls. It does not qualify every higher-order function or backend.
No full release rehearsal, commit or publication is part of these results.

## Local input hashes

```text
ab6ca0ce21f2ada8ab68873403d2b8a78c516c9bf69472e8fdda3eaa57363ce3  target/debug/prpl
246fdb1d1d3bd41e3b9d78d5fbed096182c3bfdbbb2522a3a8d62aab83eef394  runtime/embedded/analog.prpl
091d463e02497251b5bfce7ec6b7750a394b6ef134c4c7b388ffb11f5c962787  runtime/embedded/analog_test.prpl
16881f793d2e1fe23cc533f0f84eb2aedda4c50bfa1f79c8a0bd44c41a1953c7  runtime/embedded/bus.prpl
eda2ca28b8a225852e2ebae2c794041bd3a278fc53453414322730ed8f5f0bf5  runtime/embedded/bus_test.prpl
bcc2774f6e780ea5abe0fb248b3f3c7fdd962af03192d915603401a2a4124417  runtime/embedded/hid.prpl
fd28eb9b9b43dce5fd49d4fe88b7309a188eb3cb203b10dbad7809af7f3979d7  runtime/embedded/hid_test.prpl
33a2b02e270b5e295c0376ff24174d346038824bf538f7539c5ddc0567ea6e3e  runtime/embedded/mcp2518fd.prpl
3d711934f14e67fb67c8e5ea4075e8b435da02ad619680cc4b2a5933858f66ed  runtime/embedded/mcp2518fd_test.prpl
9bd23d811f15714dedc2731a5f4898d3c3eeb92e3b506119589597389166262f  runtime/embedded/signals.prpl
94e4129c9ea9354b3d71fc34f59e65211503adcc48d1a0d2f8d0179a8123f3f7  runtime/embedded/signals_test.prpl
7455c0dac9224bacc01e3b2ba118284a85bd8f1b661f4c8c2176fa8d85a7872e  examples/embedded_mcu/hid_input/main.prpl
808c8491305089e903a3da6a114b80280b74847ba9d14604621b7247fc6db147  examples/embedded_mcu/hid_input/pkg.toml
506932a390985c92b836444342c2b21cf25ebac7cbd3fa6c8bc9a0c5776ac4f1  examples/embedded_mcu/register_probe/main.prpl
b5853320bfe669f043e04ab8dc30fda5c78256bfbc3b85f4010c34045508bac5  examples/embedded_mcu/register_probe/pkg.toml
69178e5dc68a6a33813b01c190ded4395d91a9e855742d036fb3b659d5f31816  examples/embedded_mcu/signal_loop/main.prpl
9fbac047c1f5965b12b856c12493f56e32e6d9421464f452e9b7bda3ccf4c257  examples/embedded_mcu/signal_loop/pkg.toml
978918d3c1b92ab4789b89ef7dbb6c0ea80e095e983145ff20f3c3aac3fccebf  crates/prpl-cli/tests/cli_p1_e2e.rs
68e0bc88bcf02be31e9f69d4d3ee8355b0e0637a4f19e07b0cfc83db811b11f4  crates/prpl-cli/tests/embedded_boards.rs
28e1e37fde0a79826d8678c4a1f2a2e4d34a5b0052b91897bc33f041da7a53f6  scripts/verify_embedded_qemu.sh
```
