# Embedded library and compiler follow-up

This record covers the earlier 27-test checkpoint. See [peripheral adapters](adapters.md) for later changes and checks.

Local work on top of the [initial implementation](implementation.md) at `058595f`.
Preserve the other alpha.8 requirements and separate device evidence from host execution.
The package still carries the alpha.7 version. No release or hardware changes occurred.

## Reproductions and checks

| Tasks | Owner and input | Observed behavior |
| --- | --- | --- |
| 5.9–10 | [CLI regressions](../../../crates/prpl-cli/tests/cli_p1_e2e.rs) | The VM continued past an early return. C11 emitted a value return in an integer entry point. Both now stop in entry points and tests while function results remain intact. Missing native symbols report compilation errors before memory engine comparison. The repaired program passes. |
| 45.23 | [CAN queues](../../../runtime/embedded/can_queue.prpl) | Independent FIFO depths, rejection on overflow, saturation, timestamps and recovery with a serialized producer and consumer. |
| 45.29 | [USB control](../../../runtime/embedded/usb_control.prpl) | Test packet direction, transfer identity, short reads, stalls, status and reset. Apply a new address only after successful status. See [USB 2.0 §5.5.3](https://e2e.ti.com/cfs-file/__key/communityserver-discussions-components-files/138/usb_5F00_20.pdf#page=67) and [control transfers](https://learn.microsoft.com/en-us/windows-hardware/drivers/usbcon/usb-control-transfer). |
| 45.65 | [Peripheral replay](../../../examples/embedded_mcu/peripheral_loop/main.prpl) | The freestanding build lost the first queued packet after a loop rewind. The allocator now keeps live queue storage separate from temporary values. Three host invocations reproduced both CAN lines and the USB result. |
| 44.5–6 and 44.9 | [Timing](../../../runtime/embedded/timing_test.prpl) | The 32-bit clock wraps. A late poll skips two deadlines without shifting the next tick. A bouncing input produces exactly one press and release. |
| 44.11–13 and 44.49 | [UART](../../../runtime/embedded/uart_test.prpl) and [private terminal](../../../tests/hooks/test_embedded_uart.py) | A split request sets 256 ms. The binary reply includes a zero byte. Bad checksums, invalid periods, a truncated request and an oversized envelope containing another command preserve the setting. The next 256 reads agree after setting 60000 ms. |

| 13.1–3 and 44.2 | [Preset tests](../../../crates/prpl-config/tests/board_ports.rs), [CLI](../../../crates/prpl-cli/tests/embedded_boards.rs) and [editor](../../../crates/prpl-lsp/tests/board_lsp_e2e.rs) | The same selected TOML file determines the build architecture and editor details. A conflicting fixed USB pin identifies both owners. Repair restores the build. |
| 13.6 and 13.8 | [Subset and object audit](../../../crates/prpl-backend-c11/src/embedded.rs) | An explicit malloc declaration previously passed C emission. Reject hosted heap, socket and thread imports before emission. The symbol audit rejects unknown helpers. A declared UART driver compiles after repair. Audit the final link separately for the implementation behind each external function. |
| 13.9–11 | [Emulator checks](../../../scripts/verify_embedded_qemu.sh) | ARM, RV32 and RV64 Linux user-mode programs matched VM output including newlines. The bare Cortex-M4 and RV32 sensor links have a minimal entry point. No board boot occurred. |
| 44.4 and 44.10 | [Interrupt header](../../../crates/prpl-backend-c11/c_src/embedded_irq.h) and [guard fixture](../../../formal/cbmc/harness_embedded_irq.c) | Two slots, a saturated counter, cancellation, stale tokens and replacement. The foreground delivers callbacks outside the guard. Board-specific interrupt exclusion and memory barriers still need physical testing. |
| 44.26 and 45.64 | [Board report](../../../crates/prpl-cli/src/commands_audit/board.rs) | Checked all seven preset files against expected TX pins, CAN and USB declarations. The report shows unverified drivers, compilation and physical operation. Unknown silicon rules stay unknown. |
| 44.27 | [Passive discovery](../../../scripts/inspect_serial_bridges.py) and [fixture](../../../tests/hooks/test_serial_bridges.py) | Linux sysfs reported one cp210x bridge, 10c4:ea60. The trace contained no serial device opens. Missing metadata stays unknown. Multiple bridges yield separate results. An active probe request fails. |
| 44.40–41 | [Telemetry replay](../../../runtime/embedded/telemetry_test.prpl) | Reject bad checksums, duplicates and stale samples. Skip two samples across rollover. Preserve stream position on reconnect. Start fresh on a different boot ID. |
| 45.66–67 | [Cross-build regressions](../../../crates/prpl-cli/tests/embedded_boards.rs) | Detect a missing header and reject an object path colliding with its header. RP2040 previously imported two host atomic helpers. Both replay objects now pass the symbol check. The embedded arena requires a single foreground owner. |

## Fixed memory checks

The [harness](../../../formal/cbmc/harness_embedded_slab.c) checks allocation, release, split, reuse, coalescing, exhaustion and rewind.
The bounded allocator and interrupt checks passed with both 32-bit and 64-bit CBMC data models.
The 32-bit run uses Zig's musl headers because the container lacks multilib headers.
The host sanitizer checks also exercised an unaligned 131-byte limit with spill forbidden.
Mull detected 46 of 46 tested allocator mutations with address and undefined behavior sanitizers active.
An earlier survivor motivated checking the copied bytes. These results cover only the fixture.
The interrupt check detected 13 of 13 mutations. The host runtime's own Mull score was 83%.
All seven runtime stages passed. Each host replay used 18272 bytes at return with a 32768-byte arena.
This measures occupied space at that point. It excludes maximum stack use and does not establish a hardware memory budget.
Cross-compilation supplies separate evidence about object targets.

## Next device checks

Confirm the board revision and module before assigning pins. Link the matching drivers and verify the image layout.
The host provides esptool. Neither idf.py nor riscv32-esp-elf-gcc was on the inspected path.
Keep 44.36 and 44.50 open for physical commands and binary transport. Check an external SPI controller on an identified isolated fixture.
The host tests use synthetic bytes and open no connected device. The USB replay omits enumeration and device classes.

## Repeat the local checks

Use the repository toolchain on local main. These commands exercise the compiler, the 27 portable PRPL tests and the example adapters.
The offline QEMU and C11 checks need the local toolchain image.
Use the [guide](../../../docs/guides/gpu-and-embedded.md) for individual command examples and expected replies.

```bash
set -e
cargo build --locked -p prpl-cli
cargo fmt --all -- --check
cargo clippy --locked -p prpl-config -p prpl-backend-c11 -p prpl-cli -p prpl-lsp -p prpl-vm --all-targets -- -D warnings
cargo test --locked -p prpl-cli --test cli_options --test cli_p1_e2e --test embedded_boards
cargo test --locked -p prpl-backend-c11 --test embedded_and_container embedded_
cargo test --locked -p prpl-config
cargo test --locked -p prpl-lsp --test board_lsp_e2e
cargo test --locked -p prpl-vm -p prpl-backend-c11 --lib
target/debug/prpl fmt --check examples
target/debug/prpl fmt --check runtime/embedded
for file in runtime/embedded/*.prpl; do target/debug/prpl check "$file"; done
for file in runtime/embedded/*_test.prpl; do target/debug/prpl test --vm "$file"; target/debug/prpl test "$file"; done
python3 -B tests/hooks/test_embedded_uart.py target/debug/prpl
python3 -B tests/hooks/test_serial_bridges.py
python3 -B scripts/inspect_serial_bridges.py
python3 -B tests/hooks/test_candidate_cli.py target/debug/prpl
bash scripts/verify_embedded_qemu.sh
bash scripts/verify_runtime_c11.sh
python3 -B scripts/verify_proof_reference.py
python3 -B tests/hooks/test_proof_results.py
target/debug/prpl doc --check docs/books_doc_test.prpl
target/debug/prpl doc --readme --check docs/readme_doc_test.prpl
python3 -B scripts/generate_web_bundle_data.py --check
python3 -B scripts/check_docs_standards.py
tooling/standards/run.sh tooling/standards/check.py
tooling/standards/run.sh tooling/standards/readers.py
tooling/standards/run.sh tooling/standards/complexity.py
```

All checks above passed. The CLI coverage includes 14 candidate contracts and nine embedded cases.
The generated site matched 594 files with zero broken links. The reader check covered 311 configuration and environment entries.
This is a local working tree. Release coverage, full mutation qualification, hardware validation and publication remain open.

## SHA-256 for the follow-up

The emulator script reported these stdout digests for the VM and each of the three user-mode targets.
The object paths below belong to the local check directory. The objects contain no board startup or physical driver implementations.

```text
bf876e3d99723d081e5422b3350f4a3758e140ec5c6a7ba5310f3ee394e9bb26  sensor.stdout
a06212e6b55e4f65f3e30b578a63031333dd8c1fc125af8bd36c93c31506c04d  peripheral_loop.stdout
8e05c4edc99929b07f4135b5bbfb19a8847c6413d6563c90b31c7b032a1f7bf6  target/debug/prpl
99e64fe83681e43e1d6c7e8a0ce67835aece508ff570d2120d1601fc4cfffe40  runtime/embedded/can.prpl
bc167ff056f0d74a6e3d12eab08154b09f7feb6ca35804b6f13d591525397ac8  runtime/embedded/can_queue.prpl
ebbd34b9a5e4c470a32b02fc7f246a470360c87fda3bdaca19ee6f5be1956e12  runtime/embedded/can_queue_test.prpl
5742a683c9e159b7611d75554008be3e3c025350ef261b306cda02d8c3599255  runtime/embedded/isotp.prpl
2c4ca6d30c4ed9d51442788f60e646535fed9cccd06c6426e4b7f30868ca72bc  runtime/embedded/peripherals_test.prpl
43a20e842a34a99e035112441dcf5283b994bd5ec4062a36f67241ef7dbb8ebf  runtime/embedded/serial.prpl
3ab03b4f764c9ca1de693d718d5e0d24f59fe61aaa421d56ca3f397d7164c328  runtime/embedded/telemetry.prpl
75c4e6608c149b9c25a12296a483d9d4eb4074da70be2a651adfecf0f43d3a5b  runtime/embedded/telemetry_test.prpl
7a22dbb6cf014921211a80f63b2cc4674c39f04544ef54ccdf2999f956dad053  runtime/embedded/timing.prpl
7f2b97a5824342050dd498b91ac91c8acc06784d8a25e1c543f3967810a87239  runtime/embedded/timing_test.prpl
21fe66ad66f09aa02a2509cd73c7060e1c73861a31c6ecdead3d5c0d0172be07  runtime/embedded/uart.prpl
b1456e09f938e46a2337b0ec2856fd5af14053132739af90660e0c067c2fe603  runtime/embedded/uart_test.prpl
49e76ca07ea3b31e1fa1c4c4ab2670a4b483a928739a3aad8a61df13ac46ea04  runtime/embedded/usb.prpl
c55db9ec96698ee95097386f46629b0dff38cd09282c904379566257f7552a55  runtime/embedded/usb_control.prpl
ee3f184c68218f3e3e180659164408fcc954fdc87d4873c6116512667f1405c1  runtime/embedded/usb_control_test.prpl
b9ee9f7ddda9cfe1e30a461bc6fe3787b8f0e62786f15da79e2e926be7622f88  examples/embedded_mcu/peripheral_loop/main.prpl
2063b7eb7f6e151bad5d368055aecd86987bcdbcee05a313636c31625ed1b7ff  examples/embedded_mcu/peripheral_loop/pkg.toml
eb156fd8bb58194c1b74e481797070a9b13fecbe9683a959dec4124e1719e34a  examples/embedded_mcu/uart_console/host.c
54b30478f8bd89319bc8322a02f6df3d066daf48d79b19af1403802e67ebeaa9  examples/embedded_mcu/uart_console/main.prpl
6221065e3d0d269c0fbcaf31369e73a0f336c6a5b99a076dfc264c1269e92a3b  examples/embedded_mcu/uart_console/pkg.toml
473ae6aa9fae2108edd524c4ed20c5113001357f60a8a23d072a62dcaa418103  crates/prpl-backend-c11/c_src/embedded_irq.h
76c64243a54eef7f2575c60966130b79c05a2c9e17a0b08ed04eaaeaef62f0c1  crates/prpl-backend-c11/c_src/embedded_slab.c
a1c096946465a7d2cd1a44de998e0cfda090606c640a210b4c9eaa75a5ae9673  formal/cbmc/harness_embedded_irq.c
e66c37788a906078521897505af94cc589014ac6f3b5e2595d6982fe9c84ab4e  formal/cbmc/harness_embedded_slab.c
d0780933d8e57e1cab42a1d8ef36e80a0a64c9b2e6cfdee04ac9d16d87e373d4  tests/hooks/test_embedded_uart.py
e32744957d62f691fc3e74ce4ccad46b6b8a2a35ea274ddeb0d7419a271e0cee  scripts/verify_embedded_qemu.sh
e49e0e49056a6a00a9d9c4148469961d5eaa4056a384e420e50f8d2fcbbab97a  scripts/verify_embedded_mutations.sh
2dfcbfd5395342a39704da304901f0f99176649d2e9ad175621453b438cf7f58  target/peripheral-check.nQ4EGfwS/loop.o
59f58a5138412484f4838bd0931f6ed335737b41c44d0e2b59c1f882db7342ef  target/peripheral-check.nQ4EGfwS/loop-arm.o
f323d91895623bc982fbe36809311fa1df4b026edfe02fe763c68209c50bdc58  target/peripheral-check.nQ4EGfwS/console.o
```
