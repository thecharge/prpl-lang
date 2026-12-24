# Station analysis

## Streaming ten million readings

Tasks 34.11–14 build on sections 11, 17 and 22.
The [program](../../../examples/etl_1brc/main.prpl) passes each complete window to `frame.group_fixed`.
The [native scanner](../../../crates/prpl-backend-c11/c_src/std_frame_fixed.c) splits only at line endings.
Workers borrow their input and use separate maps. The caller copies every returned key after joining all readers.
The [VM](../../../crates/prpl-vm/src/builtins_rt/frame/fixed.rs) uses ordered keys and wide sums.
Both narrow the final sum after processing every occurrence of each key.

The original row parser took over eleven seconds for ten million rows.
The first replacement retained each input block until the outer 64 MiB budget failed.
The [window check](../../../crates/prpl-backend-c11/src/emit_val/stmt/window.rs) permits direct synchronous grouping while preserving ownership for escaping text.
An oversized row with a final newline also bypassed the original check. The program now counts bytes.

Run `PRPL_NO_CACHE=1 python3 -B tests/hooks/test_station_windows.py target/debug/prpl`.
VM, C11 and LLVM rejected nine malformed rows with F001 and no output.
The original native program gave the same message for a malformed temperature.
All three rejected oversized ASCII and Unicode keys. An exact 65,536-byte record and subsequent CRLF input succeeded.
A key from the first window survived six windows of later updates.
The [frame cases](../../../tests/language/frame_groups.prpl) cover signed limits, intermediate cancellation, invalid rows, ordering and recovery.
Chromium matched all 129 rejected frame programs and 177 expected output lines.

Run the [benchmark and paired commands](../../../benchmarks/etl_1brc/README.md) with an empty output directory.
The 144,002,012-byte input has SHA-256 `6850facfa410314481dd6da8c85b61dd0c13effceb5b6287764a6a039ad10486`.
The independent generator computes totals before formatting temperatures.
At 100,000 rows C11, VM and ThreadSanitizer returned `9e98f26e7bff985946925fe086ff1a77aa909f19c51247cab796735224e4e387`.
At ten million rows ASan and UBSan returned `a4438684c4d0c405cb9190618d4b547c29e9be66dead5a0027003f4ebffd030a`.
All three native worker limits matched that digest.

The [paired report](../../../benchmarks/etl_1brc/paired.json) pins both programs, inputs, host, tools and compiler.
Two independent release builds produced identical compiler bytes. Both still identify themselves as alpha.7.
The [single runs](../../../benchmarks/etl_1brc/etl.json) finished in 1.252, 1.233 and 1.257 seconds at 1, 8 and 16 workers.
The largest sampled RSS was 4,356 KiB. Every paired candidate run also passed both limits.

| Eight workers, ten pairs | Median seconds | Range in seconds | Median peak KiB | Range in KiB |
| --- | ---: | ---: | ---: | ---: |
| Original splits | 12.174 | 11.923–12.390 | 9,426 | 9,236–9,664 |
| Fixed-point groups | 1.233 | 1.208–1.320 | 3,464 | 3,328–3,776 |

These runs compare two programs using the same compiler. They do not measure scaling across worker counts.

## Small table walkthrough

The [example](../../../examples/etl_1brc/analysis/README.md) extends the streaming station project with a small in-memory analysis.
Run the walkthrough from its own directory. The root [delivery checks](../../../scripts/verify_delivery.sh) build the native helper separately.
The helper uses the Rust [Arrow frame interface](../../../crates/prpl-interop/src/frame.rs).
PRPL owns validation, grouping, rolling summaries, the trend, frequency analysis and SVG rendering.
The general language array and frame operations in sections 16 and 22–25 remain separate.

## Rows and calculations

The [independent generator](../../../tests/hooks/test_station_analysis.py) reproduced both input files byte for byte.
The files include a comma inside quotes, missing data and two different patterns of temperature change.
The CLI ran all four checks in the VM, native C11, optimized C11 and LLVM.
Seven records failed. Record 7 lacks a temperature and 9 names an unknown station.
Records 10 and 21 arrive out of order. Records 11, 12 and 13 have invalid temperature text, minute and range.

SQLite independently joined the other 23 records to station altitudes.
It computed a three-observation sum and count window for every accepted record.
At minute four Hill has 115 tenths across three observations. Its gap precludes a uniform spectral analysis.
Ridge has one reading. Fitting fails explicitly and requesting its chart leaves stdout empty.
The repaired input runs again. A duplicate station also fails before output.

The regression reference uses Python statistics. The frequency reference sums complex exponentials.
Port starts at 120 tenths and rises by two per minute.
The largest positive-frequency coefficient of the detrended samples occurs at bin four of sixteen.
The SVG check compares every sample and residual coordinate, line endpoints and axis labels.
A gap lifts the pen. The unit test mapped (2,3) to (20,70) with an inverted vertical axis on both memory engines.

## Transfer and recovery

The native [archive helper](../../../crates/prpl-interop/examples/station_archive.rs) consumes the program's JSON lines.
It checks each record ID and requires a final count.
Empty streams, a truncated suffix, repeated IDs and the wrong count left the previous file intact.
The new file retained all 30 records. PyArrow 19.0.1 independently matched every ID, original field, rejection reason and nullable value.
The Rust reader also compared the complete batch before projecting the measurement and ID columns.
Filtering materializes accepted rows. Borrowing the resulting signed 64-bit measurements gave a sum of 2364 tenths.

All three [frame tests](../../../crates/prpl-interop/tests/frame.rs) passed, including rejected column names, lengths and null masks.
They checked aligned borrows after filtering and slicing, signed zero, NaN, empty strings, nulls and 16,387 projected rows.
The seven interop tests passed. Cargo deny passed advisory, source, ban and licensing checks.

## Browser

Chromium opened the project through the IDE. The [test](../../../web/test_gauntlet.mjs) changed the window to two readings.
Hill then reported 75 tenths across two observations. The same test opened Tools & Options.
It requested Port by name, received SVG and checked the native-only Parquet diagnostic.
The JSON output and restored summary ran successfully. All 21 web tests passed.

This covers 32.1–8 and 32.10 on Linux x86-64.
The browser prints markup. The local Rust helper handles file export outside the IDE.

## Installed replay

The [offline installer test](../../../scripts/verify_linux_archive.sh) prepared two Linux archives from clean builds.
Both compiler binaries had SHA-256 `1f978ab844cea4e616ea70fd8a3391be20671ce49a4b85a63d422e1c46faffa1`.
Both archives had SHA-256 `8ce6466c0b190dd87f5c30e459f9657d667519a3a61b38df33b44b4b8a443e9d`.
The installed tools printed their existing alpha.7 versions. This rehearsal preceded the subsequent deferred cleanup and board driver changes.

The [native replay](../../../scripts/verify_station_install.sh) loaded the installed compiler from `target/linux-install.JW7b94FI/prefix/bin`.
It copied only the four project inputs and separately compiled Rust helper into `target/station-install.jHidpCZu`.
Each command started with an empty environment plus the new home, tool path and disabled compiler cache.
The summary, insufficient sample, 32 SVG marks and Parquet readback passed.
Process traces showed no Python execution in the replay. This covers 32.9 for that checkpoint.
Rebuild both compiler archives for the final candidate.

The newer streaming checkpoint used compiler SHA-256 `5c0dbfec85f2a5f6388db0d9fd61974923e73dcce9757c3d48118f8f6614c7f4`.
Both local archives matched `51742d2796cd1f0a85eb81cbd1557640fd1e20aa979b959695aa9f1bc9c80db5`.
The offline installation in `target/linux-install.CnMr2U1t` passed the station, meter, taxi and journal replays.
VM storage changes followed those builds. Repeat the checks before release.
