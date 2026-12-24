# Embedded work on local main

On 22 December 2026 the working tree used base `058595f`, rustc 1.96.0 and Zig 0.14.0.
The local debug compiler still uses the alpha.7 package version. These results cover the working tree only.
See [tasks](tasks.md), [the board matrix](design.md) and [the walkthrough](../../../docs/guides/gpu-and-embedded.md).

## What changed

| Tasks | Inputs and owner | Expected and observed results |
| --- | --- | --- |
| 45.1–4 | [Board definitions](../../../crates/prpl-config/src/board.rs) and [port rules](../../../crates/prpl-config/src/board/ports.rs) | Reject unknown protocols, mismatched signals, zero rates, wrong architecture, duplicate ownership and invalid selected boards. A repaired declaration resolves. |
| 45.5–8 | 45.1–4 and [build settings](../../../crates/prpl-cli/src/commands_build/embedded.rs) | Package selection takes priority in the same directory. Check ARM and RISC-V ELF headers. Refuse an MCU mismatch and an arena consuming all RAM. Valid builds then succeed. |
| 45.9–10 | 45.1–4 and [editor tests](../../../crates/prpl-lsp/tests/board_lsp_e2e.rs) | Completion and hover report the CAN FD data rate and USB role. Compare five declarations across eight target names. |
| 45.11–14 and 45.20 | [CAN](../../../runtime/embedded/can.prpl) and [fixtures](../../../runtime/embedded/peripherals_test.prpl) | Reject out-of-range IDs, invalid flags, invalid bytes and inexact timing. Check each wire code and every payload size through 64. |
| 45.15–17 | [USB](../../../runtime/embedded/usb.prpl) | Check all 256 endpoint address bytes, eight-byte requests and descriptor lengths including a malformed suffix. |
| 45.18–19 | 45.11–17 and [bus inspector](../../../examples/embedded_mcu/bus_inspector/main.prpl) | Compare exact output across the VM, native C11 and three consecutive calls to the freestanding entry point on the host. Check both target objects below. |
| 45.27 | [ISO-TP](../../../runtime/embedded/isotp.prpl) and classic frame payloads from one sender | Reassemble up to the caller limit or 4095 bytes. Reject missing, repeated and out-of-order frames. Accept sequence wrap and skip final padding. |
| 45.40 | [LIN](../../../runtime/embedded/serial.prpl) | Check break timing, all 64 parity round trips, invalid parity and independent checksum examples. |
| 31.15 | [SAXPY](../../../examples/13_gpu_kernel.prpl) | Twice 1 plus 10 gives 12. Twice 4 plus 40 gives 48. Both host runs returned 12, 24, 36 and 48. |

The old port schema accepted unrecognized kinds. Board selection could silently fall back to another target.
The old build command ignored the selected board and lacked C61. The RP2040 also accepted simultaneous USB roles.
The new negative tests reproduced duplicate USB ownership and an STM32G0 override that returned success for RP2040.
Both now fail before emission. A matching CPU alias remains valid.

Protocol tests use fixed bytes. See [Linux ISO-TP](https://docs.kernel.org/networking/iso15765-2.html),
[Microchip LIN](https://developerhelp.microchip.com/xwiki/bin/view/applications/lin/data-link-layer/) and
[USB 2.0 chapter 9](https://e2e.ti.com/cfs-file/__key/communityserver-discussions-components-files/138/usb_5F00_20.pdf#page=274).
ISO-TP covers normal addressing and reassembly of one prefiltered classic CAN message. Flow control and live timing remain open.
The 4095-byte case measures the payload limit on the host. It cannot establish a device RAM bound.
For 45.29, pending addresses apply only after status acknowledgment. Full control transfers remain open.

## Reproduce from the root

```bash
cargo build --locked -p prpl-cli
cargo test --locked -p prpl-config
cargo test --locked -p prpl-lsp --test board_lsp_e2e
cargo test --locked -p prpl-cli --test embedded_boards
cargo test --locked -p prpl-backend-c11 --test embedded_and_container embedded_
python3 -B tests/hooks/test_candidate_cli.py target/debug/prpl
target/debug/prpl fmt --check examples
target/debug/prpl fmt --check runtime/embedded
target/debug/prpl test --vm runtime/embedded/peripherals_test.prpl
target/debug/prpl test runtime/embedded/peripherals_test.prpl
target/debug/prpl run --vm examples/embedded_mcu/bus_inspector/main.prpl
target/debug/prpl run examples/embedded_mcu/bus_inspector/main.prpl
target/debug/prpl build --mcu esp32c61 examples/embedded_mcu/bus_inspector/main.prpl -o target/c61.o
target/debug/prpl build --mcu rp2040 examples/embedded_mcu/bus_inspector/main.prpl -o target/pico.o
file target/c61.o target/pico.o
readelf -A target/c61.o target/pico.o
size target/c61.o target/pico.o
```

All commands passed. The configuration suite includes seven port tests. Four editor, three CLI, five embedded backend and 14 candidate CLI tests passed.
Twelve protocol tests passed in both VM memory modes and native C11. The inspector printed the following lines.

```text
CAN FD id=291 dlc=9 valid=true accepted=true
USB request=6 value=256 length=18
USB endpoint offset=9 address=129
```

Removing the last payload byte gave `dlc=-1 valid=false accepted=true` on both hosts.
A separate copy built with the C3 board selected by the package. These tests run without a physical board.

| Object | Expected and observed CPU | File bytes | Static arena bytes | Undefined symbols |
| --- | --- | ---: | ---: | ---: |
| `target/c61.o` | RV32IMAC | 87312 | 32768 | 19 |
| `target/pico.o` | Cortex-M0+ | 83956 | 16384 | 22 |

The objects need linking and platform support. Object sizes cannot predict total firmware flash or RAM.

## Guide and checks

The old standalone GPU snippet failed at Level 1 and used an unsupported scalar kernel at Level 3.
The revised guide uses the shipped vector program. The generated WGSL contained three bindings and a workgroup size of 64.

```bash
target/debug/prpl run --vm --level 3 examples/13_gpu_kernel.prpl
target/debug/prpl run --level 3 examples/13_gpu_kernel.prpl
target/debug/prpl build --level 3 --backend gpu examples/13_gpu_kernel.prpl -o target/scale.wgsl
cargo fmt --all -- --check
cargo clippy --locked -p prpl-config -p prpl-backend-c11 -p prpl-cli -p prpl-lsp --all-targets -- -D warnings
tooling/standards/run.sh tooling/standards/check.py
tooling/standards/run.sh tooling/standards/readers.py
tooling/standards/run.sh tooling/standards/complexity.py
python3 -B scripts/check_docs_standards.py
```

These checks passed, including 310 configuration entries, zero generated page differences and zero broken links.
No physical GPU execution was established.

## SHA-256 for the local run

```text
7487993c5149a979b0ac4a5344948c01061e4b2765e414f7b15086e75acb4643  target/debug/prpl
a15a6a703384fdde791c7059f4df34d183dfa552893fea09c821ecaef0ce4329  crates/prpl-config/tests/board_ports.rs
f5e6c7983a5ae1f4164f5d3f7c1da4dbd5a5d95a5fb3f8e22635e81805b62dad  crates/prpl-cli/tests/embedded_boards.rs
79b569b1c9cb538433e2f48c6b0197b14e77d57a9abe7a823c4d5892a7dc88a1  crates/prpl-lsp/tests/board_lsp_e2e.rs
99e64fe83681e43e1d6c7e8a0ce67835aece508ff570d2120d1601fc4cfffe40  runtime/embedded/can.prpl
5742a683c9e159b7611d75554008be3e3c025350ef261b306cda02d8c3599255  runtime/embedded/isotp.prpl
2c4ca6d30c4ed9d51442788f60e646535fed9cccd06c6426e4b7f30868ca72bc  runtime/embedded/peripherals_test.prpl
755892055b83d8a36d24509db86e6888642148a07b298ef1574cbb2019e8e0cf  runtime/embedded/pkg.toml
43a20e842a34a99e035112441dcf5283b994bd5ec4062a36f67241ef7dbb8ebf  runtime/embedded/serial.prpl
49e76ca07ea3b31e1fa1c4c4ab2670a4b483a928739a3aad8a61df13ac46ea04  runtime/embedded/usb.prpl
1f8d47bc8c9b259d59ba9ecf754cd3c80d72fa40b1c2b91b1d5585730e20f764  examples/embedded_mcu/bus_inspector/main.prpl
8adf30791a4c40ce4f0e7fa134fb3e05261676e8614dd6864338f2a9a9190b72  examples/embedded_mcu/bus_inspector/pkg.toml
12113bad50dc4baf61483502864e403a8ef0482d1a05c583a624a82481cd5d4a  examples/13_gpu_kernel.prpl
296d1649767a667f54f8346566ab370341cf622abfcbb955889e905d5a8d61d1  target/c61.o
72781c4ac5cc30b818e2eabfa36871d4bb5fc52e27c98906ef11987c9b6d20c2  target/pico.o
98f10a5b93d7d4d9a9331a5f0870d7b97018e5d80f6abbd60fd8726346c12e93  target/scale.wgsl
```

## Follow-up

Keep §13 and §44 open for linked images and identified hardware. The host bridge cannot establish the board revision.
See [subsequent implementation and checks](progress.md) for the updated local status and compiler identity.
Test onboard loopback on a capable controller. Test electrical traffic and enumeration independently.
No serial connection, reset, flash, release qualification or publication occurred.
