# Board drivers and scoped access

## Driver requirements

Run `cargo test --locked -p prpl-cli --test embedded_boards`. All 15 tests passed.
A project lists required functions per port under `[build.drivers]`.
The selected board supplies relative object paths under `[drivers]`.
Inspect `prpl config --board` for the port table and resolved driver paths.
See the [guide](../../../docs/guides/gpu-and-embedded.md) for a UART example.

The compiler checks routing, file type, ELF class, byte order, machine, ABI flags and defined global text symbols.
Absent drivers, data, local symbols, undefined references, duplicate requirements and mismatched targets fail before replacing output.
The original generic RV32 object used double precision calling conventions. The PRPL ESP32-C6 object used soft float.
The linker rejected this pair. The compiler now rejects it too.
RV32IMAC and Cortex-M0+ fixtures each resolved the application's undefined `board_rx` in a relocatable link.
The application object still needs the driver in the final firmware link.
A symbol check cannot verify a C signature, every CPU instruction, board wiring or electrical behavior.

## Serialized access

Create one slot per port. All callers share it. A positive generation means the port has an owner.
Closing negates that generation. Reopening advances it. The largest generation retires the slot.
The driver remains responsible for hardware shutdown and interrupt exclusion.
These records guard accidental reuse in serialized code. They offer no protection against forged values.

Four handle tests passed through both VM memory engines and native C11.
They cover busy slots, stale copies, exhaustion, early returns and isolated faults.
The first native build referenced a local before its declaration on an earlier return path.
The C emitter now registers cleanup at the first deferred statement in each group.
Five sanitizer tests checked deferred calls, reverse order, registration and fault handling.
The compiler suite passed 674 Rust tests. Workspace Clippy passed with warnings denied.
`scripts/verify_peripheral_faults.py` detected all 25 selected changes, including three handle defects, and passed after restoration.

`tests/hooks/test_embedded_uart.py` exercised commands over a private pseudo-terminal.
The C61 build emitted a 124412 byte object with a 32768 byte slab.
Neither check exercised physical UART hardware.
