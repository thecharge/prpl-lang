# Embedded restart, capture and USB checks

This local alpha.8 work follows [portable adapters](adapters.md) on main at `058595f`.
The compiler still reports alpha.7. The checks use Linux x86_64, Rust 1.96.0, Zig 0.14.0, GCC 13.3.0 and Python 3.12.3.
See the [guide](../../../docs/guides/gpu-and-embedded.md) for example inputs, expected output and driver responsibilities.

## Failure and recovery

The [synthetic replay](../../../examples/embedded_mcu/telemetry_replay/README.md) and
[recorded samples](../../../benchmarks/embedded/telemetry.json) cover the portable part of 44.46–48.
The host VM, generated C and two executions of a generic linked RV32 ELF matched each filtered value.
The sequence crosses zero, skips one reading and rejects a duplicate, a corrupt packet and a stale packet.
Changing 226 to 225 in a temporary copy recovers sample 900. The VM and native program both printed
1000, 1050, 987, 965, 823 and 1700. A restart resets the filter to 1700. One gap remains.
The original host replay took 27.142 µs p50 and 34.596 µs p99 over 1,000 calls after one warmup.
Exit use was 40,664 bytes on Linux and 37,816 on emulated RV32, with a 65,536-byte slab.
No board timing, peak memory, physical capture or flashable C61 image follows from this test.
The [package check](../../../tests/hooks/test_embedded_results.py) rejects stale archives, changed input,
incomplete timings, mismatched filters, invalid RV32 events and unsupported physical claims.
The first archive failed comparison after a complexity repair changed `measure.c`. The sample and ZIP were rebuilt.
Two Linux bundles matched SHA-256 `ef691f5304d3e535c2ed09071c723583581a4ad8f157c6e9ef59388381466642`.
Installation under `target/linux-install.nIqfSzhY` passed all three replay checks, the serial test and four stream tests.
The installed compiler still reports alpha.7. The local site passed link checks across 647 files.
The portal checked 83 pages at 100% and 200% zoom. Physical C61 evidence remains open for 44.46.

The [stream driver](../../../runtime/embedded/streams.prpl) covers 45.57 and 45.60.
Returning a record per sample exhausted a 16 KiB slab after repeated calls. Returning scalar carry fixed the failure.
The [independent convolution and panel traces](../../../tests/hooks/test_embedded_streams.py) passed under ASan and UBSan.
They exercised generated C for RP2040 and ESP32-C61 on Linux. Both objects cross-compiled.
The check covers five decimation ratios in both bit orders and 1,024 samples at ratio 64.
All eight RGB565 colors and sixteen bytes matched. Interrupted writes, padding and retries passed.
All 20 library suites passed on both VM memory backends and native C11. Eight new stream mutations were detected.
Physical audio and display qualification remains separate.

### Camera row replay for 45.61

The [camera interface](../../../crates/prpl-backend-c11/c_src/embedded_dma.h) reserves full rows, including final padding.
The [adapter](../../../examples/embedded_mcu/camera/replay.c) takes width, height and pixel pitch as three little-endian 16-bit integers.
It gives the generated PRPL panel driver only complete RGB565 frames. Each output row omits padding.
Run `python3 -B tests/hooks/test_embedded_camera.py target/debug/prpl`.
Three [tests](../../../tests/hooks/test_embedded_camera.py) passed under ASan and UBSan for both generated C variants.
The corresponding Thumb and RV32 objects cross-compiled. Neither executed on a board.

Five valid shapes include 127 pixels per row at pitch 128 and a 32 KiB single row.
Six invalid layouts failed before capture. Empty, short and excess transfers returned no pixels. The repaired transfer passed.
The [model](../../../formal/cbmc/harness_embedded_dma.c) also covers delayed quiescence, failed cache recovery and stale completion.
An initial division-to-multiplication mutant survived. A two-row case with stride `SIZE_MAX / 2 + 2` now detects it.
All seven C11 stages passed, including both CBMC widths. Mull reported 100% on slab, interrupt and DMA, 81% on the host library.
45.61 still requires a frame from a physical camera with independently checked rows.

| Task | Reproduction and outcome |
| --- | --- |
| 5.12 | Six native consumers failed after adding an I²C helper call inside a ternary. The package rewriter skipped all three operands. [Conflicting function names](../../../crates/prpl-cli/tests/module_bindings.rs) now produce 7, 8 and 70 in order. |
| 44.20, 45.55 | [Restart fixture](../../../tests/hooks/test_embedded_restart.py) arms and refreshes a 500 ms process timer. A stopped watchdog returns normally. A stalled child dies from SIGALRM. The supervisor then supplies code 3 on restart. The injected brownout code 4 becomes current after a successful retry. The previous boot code remains 3. |
| 44.21, 45.74 | [Storage](../../../runtime/embedded/storage.prpl) commits one 32-bit value in two dedicated erase units. Each has a format tag, generation, value, both complements and a final marker. A verified append now returns both records. A second full read previously exhausted 16 KiB on update. Missing previous data after commit yields an uncertain outcome. Reload before retrying. |
| 44.22 | [Sleep and wake](../../../runtime/embedded/power_test.prpl) cover early and late wake, wrap and loss of retained state. The host requests 20 ms of sleep. The parent compares elapsed time with its own clock and checks 16909060. |
| 45.41, 45.73 | [Receive ring](../../../runtime/embedded/uart_dma_test.prpl) tracks elapsed time and the producer count across wrap. It defers unread data when the parser queue fills. The capture loses two bytes, discards two stale bytes and delivers sample 7 once. |
| 45.42–43 | [Target transactions](../../../runtime/embedded/targets_test.prpl) check all 256 wire bytes at I²C address 72. A ten-microsecond deadline survives wrap. The SPI adapter separates partial, complete and excess frames at select edges. The replay retries a short transfer and receives 1 and 0. |
| 45.44–45 | [Media adapter](../../../runtime/embedded/media.prpl) checks spans before access and splits requests at page or sector boundaries. The [byte comparisons](../../../tests/hooks/test_embedded_media.py) check every byte of the image and buffer after each request. |
| 45.62 | [DMA model](../../../formal/cbmc/harness_embedded_dma.c) separates device and CPU views. Release requires quiescence and successful cache maintenance. A failed reclaim can retry without stopping twice. Stale tokens cannot release a replacement transfer. Generation exhaustion refuses reuse. |
| 45.75 | [Spelling fixture](../../../tests/hooks/test_spelling_workspace.py) accepts bus acronyms while detecting a misspelled word beside them. Correcting the word clears the finding. Delivery also checks the runtime package. |
| 45.76 | [Composite configuration](../../../runtime/embedded/usb_routes_test.prpl) rejects conflicting endpoints before publishing the table. The corrected configuration routes 1 and 129 to interface 0 and 130 to interface 1. Tests cover every possible address byte and all truncated prefixes. |

The storage fixture uses an unlinked, 96-byte file. Named files are refused.
Each slot pair has 48 bytes and separates settings from reset history.
Each update erases 24 bytes and programs 24 bytes. A child exits at every boundary from 0 to 48.
A fresh process reads the result and another write checks recovery.
Each memory profile covers 49 initial writes and 98 replacements. The 18 host tests passed across both profiles.
The host also checks repeated unknown causes and raw codes from 0 to 65535 at their boundaries.

The disposable media example uses 2048 bytes for each image and buffer. Source bytes use seed 45044 and card bytes use 45045.
The five tests run 32 requests per profile with GCC address and undefined behavior sanitizers.
At byte 255, a 258-byte write splits into 1, 256 and 1 bytes.
Protection detected before programming leaves the whole region unchanged. Late protection of the final page leaves 257 confirmed bytes.
At byte 511, a 514-byte read copies 1, 512 and 1 bytes from three full sectors.
Failure of the second read changes only the first destination byte.

The fixture uses the page constraint described in [Infineon's Quad SPI programming guide](https://community.infineon.com/gfawx74859/attachments/gfawx74859/twnor-flash/1203/1/flash.pdf#page=61).
See [Espressif's SDMMC API](https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/storage/sdmmc.html) for the full-sector read contract.
Physical flash timing, chip protection registers and card transactions still need independent measurements.

See [I²C address and clock timing](https://www.nxp.com/docs/en/user-guide/UM10204.pdf#page=12)
and [Linux I²C target events](https://docs.kernel.org/i2c/slave-interface.html).
For SPI and USB, see [SPI transfers](https://docs.kernel.org/spi/spi-summary.html)
and [USB 2.0 sections 9.6.3–9.6.6](https://e2e.ti.com/cfs-file/__key/communityserver-discussions-components-files/138/usb_5F00_20.pdf#page=293).
USB routing accepts ordered interfaces with setting zero and standard full-speed bulk or interrupt endpoint descriptors.
A real controller can impose tighter endpoint restrictions.

## Slab observations

Each original example exhausted a 16384-byte slab. The original measurements used a 32768-byte slab.
The revised examples finish with 16384 bytes available at startup. These figures measure storage at return, excluding stack and peak usage.

| Input | Original bytes | Revised bytes | Change |
| --- | ---: | ---: | --- |
| Serial capture | 16744 | 11896 | Construct the cursor once per poll. |
| Settings and boot updates with two records | 17688 | 13688 | Reuse the verified history. |
| Composite USB conflict and retry | 19608 | 11832 | Build the descriptor directly without temporary lists. |

GCC compiled the emitted C with `-O1 -fsanitize=address,undefined -fno-sanitize-recover=all`.
The capture and composite programs each ran three times. Storage at return stayed constant.
For restart, both profiles started with values 20 and 30 at generations 0 and 1.
Updating settings to 200 or logging cause 3 returned generation 2 and previous value 30.
No sanitizer diagnostic appeared in these runs.

| Single VM run | SHA-256 of standard output |
| --- | --- |
| serial_capture | `63595dc2089b7aeacbea5d3b86a78a6468bf602425b48ac61f7f7778d836fa62` |
| usb_composite | `45aec66cb8eaa65648a2139766e952205ddafc75acc9e95d73d3af5c1b7f90f6` |

## Repeat from the checkout

```bash
set -e
export PRPL_NO_CACHE=1
cargo build --locked -p prpl-cli
cargo test --locked -p prpl-cli --test module_bindings --test embedded_boards --test runtime_parity
cargo test --locked -p prpl-pkg --lib
cargo test --locked -p prpl-spell
for file in runtime/embedded/*_test.prpl; do
    target/debug/prpl test --vm "$file"
    target/debug/prpl test "$file"
done
python3 -B tests/hooks/test_embedded_restart.py target/debug/prpl -v
python3 -B tests/hooks/test_embedded_media.py target/debug/prpl -v
python3 -B scripts/verify_peripheral_faults.py target/debug/prpl
python3 -B tests/hooks/test_spelling_workspace.py target/debug/prpl
target/debug/prpl spell --check runtime/embedded
bash scripts/verify_runtime_c11.sh
bash scripts/verify_embedded_qemu.sh
```

All 14 embedded CLI checks passed, including repeated freestanding execution and object inspection.
All 74 peripheral tests passed in both VM memory modes and native C11.
Seven programs matched the VM under ARM, RV32 and RV64 QEMU user mode for 21 comparisons.
The sensor also linked without a host runtime on Cortex-M4 and RV32. No emulated process booted a board.
The seven language book tests and 24 delivery hook tests passed.
Spelling checks covered 37 embedded files, 179 examples, 62 documentation files and the README.
The site build contained 594 files with zero broken links. Ownership and complexity checks passed.

The C11 runtime gate passed all seven stages. The DMA harness uses bounded CBMC checks with unwind 10 under two integer models.
Mull reported 100% on the selected embedded slab, interrupt and DMA files and 83% on the host library.
The checks model a serialized owner. Board drivers must enforce cache alignment, barriers, interrupt serialization and actual device shutdown.

Task 45.77 adds [22 selected VM faults](../../../scripts/verify_peripheral_faults.py) across six modules.
Two changes originally survived. These ignored a failed first slot read and rejected the maximum valid boot code.
The revised tests caught all 22 with named failures. The original suites passed before and after each module's run.
An unchanged module used as a fault failed the gate as expected.

## Remaining work

The passive bridge inventory still lists `10c4:ea60` with `cp210x`. It cannot establish the board revision or module.
Confirm both before selecting pins or a firmware image. No device was opened, flashed or reset.
Keep 45.33 open for independent host enumeration of a physical composite device.
The temporary file, host timer and simulated bus responses leave electrical behavior and physical power loss unverified.
Next, compare the portable calls with the selected flash and card drivers before using physical media.
See the [task register](tasks.md) for all remaining acceptance checks.

## Input digests

```text
67e215ee47c6f55acd911a803a70e8082ff96ce4569fc5e3e9ff25a28e06abc2  target/debug/prpl
1b2f11ac311a9a2d860f4f302a841160fe9e395eef91033745d47ad62c8beb11  runtime/embedded/power.prpl
a7d26a907ae9b8dbbc39174886d992a8611c716187d47b532b3318075f4e2945  runtime/embedded/power_test.prpl
ecfd6335d88a9a7c354e3c8ea0372f4f444ff3f08b7628b10c40cbf7a36f3227  runtime/embedded/storage.prpl
b7ec936ea6720024e82f98a6c4ca34b022adc5422c3fbbf94b6c53377df16404  runtime/embedded/storage_test.prpl
ba34b4be81c02d1c5d13d0b6e0637702afda634347be381bc4fbb4e18f03b3f2  runtime/embedded/uart_dma.prpl
2cf67c711bec0cb0a4f94788b910f963d7a079101a8f8fe6ea197d36d265c341  runtime/embedded/uart_dma_test.prpl
51da592aa3108929b39148c9d35e0a8abb5a2a78c06bd0c20dbc4a5c82425c1b  runtime/embedded/targets.prpl
fa1071b28ded75fe3951767b9cdaa0b30bff6e18fe34860a8104174fa9d12d8f  runtime/embedded/targets_test.prpl
64dd0a16bd771d3be43b580875b1abda71ef33b39f4948724a2aecc122b73f11  runtime/embedded/usb_routes.prpl
08e89289048e9c4c6358e1e6bc04d500ee97394de8462894ef3952ea04596494  runtime/embedded/usb_routes_test.prpl
8a7770831d24623bf16a3f238b92345c8b4b7a6644a9483019e543a747312037  runtime/embedded/pkg.toml
469192525e106632a83672fe6c4cddad2f3d396b1d4660e3ed85cc8438947b6f  examples/embedded_mcu/restart/main.prpl
8bd8eac45abf7d257c8c7aacb8f8c44778f293ec5a189356cb866bbe5b105dfc  examples/embedded_mcu/serial_capture/main.prpl
809e6c8a048919e5b968e86835d8614a7f61abbc9611e2c0f10fed029762ef7c  examples/embedded_mcu/usb_composite/main.prpl
46199afd9791e5b00b3f0dcc01cec91d95ad3b7ebff11e96be8fa05a66fbdc87  examples/embedded_mcu/bus_inspector/pkg.toml
0c0ad69b941d065ada694facde1124f751e4a5c5700beb9b0b01cf287d7cd145  examples/embedded_mcu/hid_input/pkg.toml
0ea2617e374a2acc6d0d739d53285c3829cc2a98587f67b49adc438bf00ef04f  examples/embedded_mcu/media/pkg.toml
67908ecde12ba6a7b67a9e2eb84d0ffba80241b80a03524c974e9902c0bd5ae2  examples/embedded_mcu/peripheral_loop/pkg.toml
9cbec40692e2c40049a0a8dd09f057c0998b0e077813266d5c264bec1b8480a0  examples/embedded_mcu/register_probe/pkg.toml
97832f52d9384110629501ea638f3646adbca19f8701955c9943ea4d7538a219  examples/embedded_mcu/restart/pkg.toml
1774689e0f762f417c4cca80c4109d44d362e121c282123b38a16a04ece26560  examples/embedded_mcu/serial_capture/pkg.toml
70df0b5f43dca5586377cdfb45d38eb460d626bde5dc83b1d05f422a37a19809  examples/embedded_mcu/signal_loop/pkg.toml
06df4eb7a16d8503b63557d02fc5beb17679892dbe3e13048f725e3ba5ef0d97  examples/embedded_mcu/uart_console/pkg.toml
1809e9d2171284273e0aec980978265b79404a6d0bcbf64cf5223976deaaf170  examples/embedded_mcu/usb_composite/pkg.toml
a7f1c024244b3ee5f4ffc8801aa8e9e4852adf78daf61bc0092bc0748484183a  examples/embedded_mcu/restart/host.c
be199daac43e343d8af4717f90be55a825a514ad8ddd9645849d5d2871f5897c  tests/hooks/test_embedded_restart.py
9f18071580ffa3eecb3509488b0bc13d944b84fd160ca4910c0f3177ed82f079  tests/hooks/test_spelling_workspace.py
36ea1501e9a2fb57fc821aff4a40c84bc6e7076fc34df661067429d4242bc23c  crates/prpl-backend-c11/c_src/embedded_dma.h
786d76d89d72b543f2f20ffa0b2e4ccb7085b777f620a6090fed791acf6ae20f  formal/cbmc/harness_embedded_dma.c
5d8e901d1a5653530eb5c531dbc8f707f4679dbfe762df08e83c480b1830c247  crates/prpl-pkg/src/bundle/rewrite.rs
dad1cf0f68bb3b90d9ae92af94f71b60ca4de6bb03797f2bf5555601968c33c5  crates/prpl-cli/tests/embedded_boards.rs
7779663deabae901784d526a801fe034c1c030bd1ee5785bac997307baceb26f  crates/prpl-cli/tests/module_bindings.rs
3ed1bc4404377ca1f9a8473027a6a1057ede9cd16df894a5ea430b39d31ef72d  crates/prpl-spell/data/words.txt
a39b370e703f0bb344693623bb109a30be3802aea6e6a4bca1763dc60f9af2c0  scripts/verify_delivery.sh
6774a58e9611659d82fb047c0bf673fba17121542d86e87647752eda6b7f03ce  scripts/verify_runtime_c11.sh
e0b8e85225605a1f8813c0d70b2d713b133682c3abc1acf8e39d457e04b0f7d0  scripts/verify_embedded_qemu.sh
286fbf893537fc1268cf94f9e0beb497a2e920fbe1887796afc15fcfb0cce10b  scripts/verify_embedded_mutations.sh
31aed8b15a296249e54068a16e0ce674e037d947ae27a0007e4987c12bd5d8fe  runtime/embedded/media.prpl
f32a81be5224618a6f245130e82a6386303c76694bd12bb3c63052aadfeb68b2  runtime/embedded/media_test.prpl
50381d562c85b3d1674dd7b73d291ed38ae7d0cc09f77af1b4335a41fd239f25  examples/embedded_mcu/media/host.c
bbc63e6beee6ae1717df414ba3f456e5ff1cb504ee6f814eddc7b087c19cc9f2  examples/embedded_mcu/media/main.prpl
b971e8fd5cde07c341b5195296cf891302c6d7bf9c53b107db5ad9f2ad343de4  tests/hooks/test_embedded_media.py
d191f765855da715faeabf6f163e3b47c361a9553fa07530ed4a46db98be5eb2  scripts/verify_peripheral_faults.py
```
