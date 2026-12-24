# Labeled data in PRPL

## CSV interchange for 23.3–4

The original call to `frame.read_csv` failed with E002. Define the following behavior before measurement.

* `read_csv(chunks,dtypes,null_marker)` reads a header followed by records from ordered text chunks.
  Supply one of text, bool, i32, i64 and f64 per column in header order. Start the new index at zero.
  Preserve embedded newlines and doubled quotes across chunk boundaries. Skip empty lines outside quoted cells.
  Accept CR, LF and CRLF records and a final record without a newline. Ignore one leading UTF-8 byte order mark.
  Reject ambiguous quoting, empty or repeated names, width changes, integer overflow and nonfinite numbers.
* `to_csv(table,null_marker)` writes CSV text with a header and LF endings.
  Use reset_index first to keep labels. Quote text including the empty string. Double interior quotes.
  Use a nonempty marker without commas, quotes or line breaks. Reject collisions with a present value before returning.
  Parse the result independently with Python CSV and pandas. Compare every value and null position.

These are in-memory codecs. They accept file contents without opening paths or adding permissions.
Keep parsing state across chunks. Store the result and per-field or per-row scratch without joining the entire input.
Check both CLI execution modes, optimized native code, LLVM, browser execution and generated C under ASan and UBSan.

All nine frame tests passed with pandas 2.2.3 and NumPy 2.2.6.
The VM, default C, optimized C and LLVM runs each produced the same CSV bytes.
Python's strict CSV reader and pandas both preserved missing values separately from empty text.
Checks included Cyrillic names, signed boundaries, embedded newlines and doubled quotes split between chunks.
Chromium matched all 97 output lines and 65 negative cases. The native sanitizer run also passed.

## Parquet for 23.5–6

The existing host adapter reads and writes Arrow batches. PRPL programs calling either frame method received E002.
Use the [file layout](https://parquet.apache.org/docs/file-format/), [physical encodings](https://parquet.apache.org/docs/file-format/data-pages/encodings/),
[metadata](https://github.com/apache/parquet-format/blob/master/src/main/thrift/parquet.thrift) and [compact protocol](https://github.com/apache/thrift/blob/master/doc/specs/thrift-compact-protocol.md).

* `to_parquet(table)` returns a list of bytes as integers. Use reset_index to store labels.
  Write one uncompressed row group of optional flat columns with plain v1 pages.
  Map i32, i64, f64, bool and text to INT32, INT64, DOUBLE, BOOLEAN and UTF-8 byte arrays.
  Use definition levels for absent entries. Keep zero, signed zero, NaN and empty strings distinct from null.
* `read_parquet(bytes,names)` selects columns in request order. An empty list selects all.
  Return zero-based positions and materialize only selected payloads. Validate names, lengths and page boundaries.
  Accept multiple row groups, required and nullable fields, and both forms of hybrid definition levels.
  Reject compressed or dictionary pages in selected columns and unsupported logical types.

Both operations run in memory with no filesystem effects on the hosted VM, native and browser targets.
Use one input byte buffer and decoded columns. Check the declared row count before reserving expanded output.
Limit each materialized table to 4,194,304 cells and each file to 64 MiB. Use the Arrow adapter for larger streams.
Check the nullable i32 projection and export in [cases](cases.md) with an independent PyArrow reader and writer.
Compare byte output across engines and test malformed files, empty columns, recovery and native sanitizers.

Three exchange tests passed with PyArrow 19.0.1. Both readers selected one i32 column from a two-group file.
PyArrow recovered both optional columns from PRPL output. The mixed test reordered five fields across 2053 rows.
Every engine retained signed zero, NaN, missing values, empty text and Cyrillic.
The readers rejected malformed lengths, dictionary, Snappy and v2 pages before a successful read.
A conflicting logical annotation initially passed the legacy UTF-8 test. Both readers now reject that mismatch.

The exact projection case passed the hosted engines and generated C sanitizer replay.
Chromium matched 168 frame output lines and 120 rejection cases. Eight reference checks passed after formatting the example.
The generated site contained 617 files with zero broken links. Compatibility replay matched 59 catalog entries and 170 commands.
The CLI digest was `5dbae5b6a6c3c76dd424c7266fc7e172e99b0a9938302cac0db1a7ef6fa1eaca`.
The projection fixture digest was `c07f11f9de981fabb1e560126627de7d7648c8c17b5a12879555a0b83c1556c7`.

## Reshaping for 23.40–41

The original calls to both operations failed with E002. Check against pandas 2.2.3.

* `pivot_table(table,index,columns,values,op)` groups by an integer or text index and a text column.
  Drop rows with absent keys. Sort each axis ascending. Reduce duplicates in source order using group semantics.
  Support sum, mean, count, min and max. An unobserved pair remains missing even for count and sum.
  A present pair with no valid samples has count and sum zero. Keep the corresponding axes for other operations too.
* `melt(table,ids,values)` repeats the identifier columns and returns variable and value columns with a fresh index.
  Visit value columns in request order and rows in input order. Use the same dtype for all values.
  Preserve every validity bit. Reject overlapping sets, repeated keys and identifier names that collide with the output.

Validate malformed schemas, empty tables, overflow and missing entries across bytecode and native execution.
Check the browser and generated C under both sanitizers. Account for the expanded result before materializing it.

Both reshaping operations passed the [sales example](../../../tests/language/frame_reshape.prpl) and an independent 80-row pandas comparison.
The comparison requests a nonalphabetic sequence of measures and checks values and masks on both axes.
Pandas originally inherited the column axis name sku. The comparison now specifies variable explicitly.
All five reductions, missing pairs, same-key duplicates and empty tables ran through four command line engines.
Chromium matched 125 outputs and 91 failures. The generated examples passed ASan and UBSan.

## Windows and summaries for 23.42–44

The original calls to these operations failed with E002. Use pandas 2.2.3 as a separate reference.

* `describe(table,names)` returns one f64 column per selected numeric input.
  Drop absent cells and reject nonfinite values or integers that cannot convert exactly.
  Report count, mean, sample deviation, minimum, three linearly interpolated quartiles and maximum.
  An empty column has only a count. A single value has no sample deviation.
* `resample(table,time,name,unit,zone,op)` bins UTC milliseconds by local calendar day or month.
  Each row needs a timestamp. Use the same offline name and range checks as std/time.
  Sort by instant and preserve ties. Label days as YYYY-MM-DD and months as YYYY-MM.
  Emit intervening empty bins with zero sum and count. Leave their other reductions missing.
  Test both 23-hour and 25-hour days in Europe/Sofia. Check a date before the UTC epoch in America/New_York.
* `rolling(table,name,width,min_periods,op,previous)` takes an empty frame from head(table,0) on the first call.
  Pass the returned carry frame to the next call. Keep at most width minus one preceding input rows.
  Return one result per input label. Count valid samples toward min_periods, ranging from one to width.
  Compare multiple chunkings including an empty middle chunk. Keep the same reduction order on every split.

Window operations use sum, count, mean, min and max. Check all engines and generated C under sanitizers.

The [exact register cases](../../../tests/language/frame_cases.prpl) exposed a missing hourly unit in the initial calendar implementation.
For 23.43 add elapsed hours. Align the first bin to the local hour containing the earliest instant.
Advance by 3,600,000 milliseconds. Show the local time and UTC offset of each bin start.
The two instants in Sofia at 03:30 on 26 October 2025 must produce separate 03:00 labels.
Keep UTC+03:00 first and UTC+02:00 second. Check skipped hours and a fractional-hour zone too.

Run the [frame tests](../../../tests/hooks/test_frame.py) at the repository root.

```sh
uv run --no-project --with pandas==2.2.3 --with numpy==2.2.6 python -B tests/hooks/test_frame.py target/debug/prpl -v
node web/test_frame.mjs
```

The [fixture](../../../tests/language/frame.json) SHA-256 is `5cdb8c444d4fb9ec3f18175051b8f1444ec4f7120bd86860965d119c9cecdce0`.
The hourly compiler SHA-256 was `6284d9a9ec9987550b5b2aaf5760b9aca33df2e164eac9e6d131bf12cbd78093`.
Six targeted tests passed for windows, calendar bins, summaries, exact register inputs and native sanitizer replay.
Four CLI execution modes matched pandas across three chunk schedules and both clock transitions.
The [example](../../../tests/language/modules/frame.prpl) joins CSV, type conversion, resampling, windows, quartiles and reshaping.
Chromium matched 157 output lines and rejected 112 invalid cases.

The exact cases produced squares 4 and 9, mean 3 and ordered pairs (a,2) and (b,4).
The split window returned missing, 1.5 and 2.5. Its carry kept one original row.
Rolling count updates incrementally. Other rolling reductions revisit each window to preserve order across splits.
The two Sofia hours kept their distinct offsets and the spring transition skipped 03:00.
Kathmandu used +05:45. Quartiles for 1, 2 and 3 matched 1.5, 2 and 2.5.

The initial float conversion printed scientific notation in hosted C and plain decimal in the VM.
Reuse decimal expansion in the hosted C formatter. Search shorter round-trip digit strings for subnormal floats.
The smallest positive binary64 now takes 326 characters in both engines. The exact decimal regression passed.

## Bounded grouping for 23.45

The original group operation holds each source row in memory and has no spill or cancellation interface.
Keep that path for ordinary frames. Add an Arrow batch reducer to prpl-interop for projected Parquet streams.
Use nullable i64 keys and values. Sort groups by key with missing keys first.
Return row count, present count and exact i128 sum. Count missing values toward rows only.

Bound the input partition by a row limit and the total external writes by a byte limit.
Zero spill bytes must permit in-memory work. Reject the first excess write before it reaches the file.
Use sorted temporary runs, combine equal keys and stream the output. Report actual written bytes and the largest partition.
Check cancellation during input and merge. Release all temporary files after rejection or iterator drop.
Count the input decoder and output consumer separately from the partition buffer.
Compare sorted answers with independent grouping under changing chunk sizes and spill points.

The [reducer](../../../crates/prpl-interop/src/frame/spill.rs) consumes the projected results of read_parquet from 23.5.
Run `cargo test --locked -p prpl-interop --test spill --test frame -- --nocapture`.
All seven tests passed. The [fixture](../../../crates/prpl-interop/tests/spill.rs) SHA-256 is `65991e3b6d9c28c10ccf564ca09393117ae01bba70b2095ae899bfe326fbc82b`.
Each grouping matched the independent ordered map on 16,391 rows including missing keys and signed extremes.
Decoding in 8,192-row batches and slicing by 23 or 1,003 rows gave identical groups and byte counts.

| Peak partition rows | Source runs | Cumulative bytes |
| ---: | ---: | ---: |
| 37 | 443 | 1,451,810 |
| 512 | 33 | 350,181 |
| 8192 | 3 | 23,124 |
| 16391 | 0 | 0 |

Two two-row runs needed exactly 328 bytes including the merge. A 327-byte budget failed.
Cancellation after 4 input rows and during merge after 287 bytes left the directory empty.
The same process then completed successfully. These byte counts exclude allocator overhead, decoder storage and operating system buffers.
The Arrow reducer currently handles i64 columns. PRPL's in-memory groupby still keeps the source table.

## Public contract

The original calls to `frame.apply` and `frame.astype` failed with E002.
For 23.18–19 check a fresh frame, unchanged input, copied validity and skipped missing cells.
Use one output entry per input row with a typed placeholder for each missing value.

* `apply(table,name,input_type,output_type,f)` checks the two literal dtypes and a unary scalar callback.
  Accept direct expression lambdas or typed named functions with immutable local bindings and returns.
  Reject externally visible effects, unresolved function values, mutation and conflicting signatures before execution.
  Check all present results, including the narrower i32 range.
* `astype(table,name,dtype)` converts present cells. Parse text with the CSV numeric and Boolean rules.
  Convert true and false to one and zero. Truncate finite floats toward zero for checked integer casts.
  Convert numeric zero to false and other finite numbers to true. Use PRPL scalar rendering for text.
  Reject the first bad cell with its column name and one-based row position. Do not return a partial table.
  Test i32 endpoints and overflow, malformed text, nonfinite floats and recovery.

Eleven tests passed after adding both operations.
The [conversion example](../../../tests/language/frame_convert.prpl) includes a typed function, a capture and a remainder with an absent divisor.
It preserves labels, other columns and the original text payload. Tests reject mutation and output from callbacks.
All four command line engines identified the first failing row for malformed text and both integer widths.
Chromium matched 111 output lines and 79 failures. Generated C passed ASan and UBSan.
Workspace Clippy, 36 standard library tests and both complexity limits passed.

Section 23 uses the [catalog](../../../crates/prpl-stdlib/src/frame.rs) and [structural checker](../../../crates/prpl-check/src/soundness/frame.rs).
Prerequisites include 4.1 for imports and 16.1 for typed numeric data. Operations below use no clock or time zone.
The [VM](../../../crates/prpl-vm/src/builtins_rt/frame.rs) serves the CLI and Chromium.
The [native implementation](../../../crates/prpl-backend-c11/c_src/std_frame.c) serves C11, optimized C11 and LLVM.
Neither provider calls Python. Each hosted provider must match the [shared expectations](../../../tests/language/frame.json).
Reject embedded imports with E015 and GPU calls with E022. Do not silently run a device request on the CPU.

* A column owns a name, dtype, homogeneous data and a separate bitmap with one bit per row.
  Bit zero of byte zero describes the first row. Set means present. Padding bits must be zero.
  Keep placeholders typed. Zero, NaN and empty text can all be valid.
  Check i32 bounds on construction and replacement. Also accept i64, f64, text and bool.
* Use the index for row order and a separate name list for column order. Reject missing or duplicate column names.
  An index holds integer or text labels. Repeated labels are legal.
  Each result materializes new column and bitmap lists. Temporary positions take at most one integer per row for filtering.
  Cell ownership excludes the immutable text storage shared by native values.
* Name ranges include both endpoints. Missing labels and disjoint endpoint runs fail.
  Position ranges clip to the row count and exclude the stop.
  Fill only absent cells. Replace only present exact matches. Match canonical NaNs and distinguish signed zeros for replacement.

## Ordered operations

The [order program](../../../tests/language/frame_order.prpl) failed with E002 before registration.
These signatures use the same hosted targets and rejection rules as the constructors.

| Call | Result and scratch storage |
| --- | --- |
| `positions(labels, key)` | An integer list of every match in input order. Allocate at most the length of the index. |
| `unique(table, name)` | A one-column frame retaining each first label and its validity. |
| `value_counts(table, name, include_null)` | Columns value and count with i64 counts. Sort by descending frequency then first occurrence. |
| `sort_values(table, name, ascending)` | A stable row permutation. Keep missing entries last in both directions. |
| `drop_duplicates(table, names, keep)` | Choose first, last or none per composite key. Preserve the surviving rows in input order. |
| `concat(left, right)` | Append rows and labels. Keep left column order and append unseen right names. Shared names need identical dtypes. |

Ordering uses indices and linear scratch space in addition to the result.
Group absent entries together without reading their placeholders. Valid NaNs form their own group. Numeric zeros compare equal.
Concatenation allocates the combined row count per output column and fills absent columns with typed placeholders and clear bits.
Reject differing index types for nonempty inputs and check total length before allocation.

## Constructor and row checks

Before registration, running the [station lesson](../../../tests/language/modules/frame.prpl) in the VM printed eight lines containing only nulls.
The [mutation program](../../../tests/language/frame.prpl) also exposed silently discarded writes through nested fields and subscripts in both engines.
Its copy test printed 10 7 10 7 instead of 100 100 10 7.
The [VM store](../../../crates/prpl-vm/src/eval/stmt/nested.rs) and [C emitter](../../../crates/prpl-backend-c11/src/emit_val/stmt/nested.rs) now resolve each key once.
Only the updated root is published. A failed index raises F003.

Compiler SHA-256 `7e24e414f1fb463054be3718dd17a0cd22d40ff9c07b266d4c75c9dd698c35b0` ran the [host suite](../../../tests/hooks/test_frame.py).
The lesson, mutation fixture and answer file had these SHA-256 values respectively.

```text
5154a09fb2b8d1ccad2de8bca6133b524fd01e6390bc5fb70fc3b704b2a72b7b
12a2d6055edbff7c607864deb3012d042367065444f996256bb3526a30840f35
5e0c907aef08a7b85abbf1a00277d0b371ff468034fdf9da90a24607a29c5a4d
```

```sh
uv run --no-project --with pandas==2.2.3 --with numpy==2.2.6 python -B tests/hooks/test_frame.py target/debug/prpl -v
node web/test_frame.mjs
cargo test --locked -q -p prpl-backend-c11 --test embedded_and_container
```

All five host tests passed. Each CLI engine matched 32 pandas results over 35 rows with repeated labels.
Chromium and all four CLI engines matched 29 output lines and rejected 23 invalid inputs before recovery.
GCC ASan and UBSan passed the mutation fixture. ESP32-C61 and GPU checks returned E015 and E022.
The initial freestanding builds included hosted frame code without its numeric helpers.
After excluding that code all six embedded and container tests passed.

* Sections 23.1–2 and 23.8–14 cover reordered names, shape errors, NaN, empty text, repeated categories and nullable masks.
  Positions beyond the ends clipped correctly. A disjoint label range failed and the adjacent hill labels returned both rows.
* Sections 23.15–17 and 23.20–22 cover missing names, collisions, doubled readings, displaced labels, exact replacement and independent copies.
  Source validity bytes stayed 77 and 3 when the first copied byte changed to zero.
* Sections 23.27 and 23.29 preserved present NaN and removed only rows missing the requested values.
  The i64 fill path also passed. Section 23.28 needs the separate i32 input.

## Order and fill results

Sections 23.7, 23.23–26, 23.28 and 23.30 build on 23.1–2 and 23.11.
The [VM ordering](../../../crates/prpl-vm/src/builtins_rt/frame/order.rs), [concatenation](../../../crates/prpl-vm/src/builtins_rt/frame/concat.rs) and [C operations](../../../crates/prpl-backend-c11/c_src/std_frame_order.c) use the contracts above.
Compiler SHA-256 `cd5cb0f7d6d738b10b44ba6e26fec2953ad6036ddc56bb8f328fd30a33881bc1` passed the same host and browser commands.
The lesson, order fixture and answer file had these SHA-256 values respectively. The mutation fixture stayed unchanged.

```text
1b0eab9327b88142d97e7c779e884abe95d54afd0f73853a292fdb089056720a
673613313aec299431088850c64292121c8f6dd3b6a363f0fe68e7cb14b3f211
9cc27513b1a4af54fe209114ac95adb564692039dfd3920821c1270d9f06d972
```

All six tests passed. Each CLI engine also matched pandas on seven ordering and counting cases with 129 nullable rows.
Chromium and all four CLI engines matched 57 lines and rejected 33 invalid inputs. Both sanitizer programs passed.
All eight catalog tests passed with `PRPL_BIN="$PWD/target/debug/prpl" cargo test --locked -p prpl-cli --test builtin_reference`.

* Labels b, a, b returned positions 0 and 2. Keeping the last duplicate of 4, 2, 4 returned rows 1 and 2.
  Unique values stayed 4 then 2. Counts for a, missing, a were 2 and 1.
* Concatenating disjoint a and b columns kept opposite missing bits. Filling b with zero produced i32 values 0 and 2.
  Filtering missing a retained only the first row. Replacing 2 with 7 left 12 intact.

## Group contract

The [group program](../../../tests/language/frame_groups.prpl) failed with E002 before registration.
Use the same hosted targets and diagnostics as ordered operations.
`groupby(table, names, include_null)` groups by one or more columns.
Exclude rows with any missing key unless include_null is true.
Order groups by first appearance and keep input order within each group.
Return a record containing representative rows in keys, consecutive rows in table and positive lengths in sizes.
Materialize both frames. Allow linear position and run storage. Validate that sizes cover the rows exactly before reducing.

`agg(groups, name, operations)` returns one row per group with its keys and requested reductions in order.
Reject duplicates and collisions with key names. Each individual operation takes groups and the measured column name.
Use at most one floating scratch vector per active group, reused across groups in native code.

| Operation | Domain and answer |
| --- | --- |
| count | Count present entries of any dtype as i64. |
| sum | Widen integer sums to checked i64. Use the fixed binary64 reduction tree for floats. Empty sums are zero. |
| mean | Convert each present value exactly to f64 and divide the tree sum by the valid count. Empty means are missing. |
| min and max | Preserve numeric dtype. Return missing for no observations. Propagate present NaN. Choose negative zero for min and positive for max. |

Sections 23.31–37 build on 23.1–2 and 23.25.
The [VM grouping](../../../crates/prpl-vm/src/builtins_rt/frame/group.rs) and [native grouping](../../../crates/prpl-backend-c11/c_src/std_frame_group.c) passed the host and browser commands above.
Compiler SHA-256 `908af268014a346fb3a5e58957ecfa72db145c1e34dd23bb5202ebf0c8e99271` passed seven host tests and all eight catalog tests.
The lesson, group program and answer file had these SHA-256 values respectively.

```text
885b2601c3aa9128c2b44305a2566521d5af1460978643a093eb4121164f2063
e60c89073cdc7d1cab3d9c9ffe74d303d9addbcfd96a21daa8980335997f4c79
34200361534e794872e3e1915a18da26a3e7e464c5e2705127098f724f60cbb0
```

Chromium and all four CLI engines matched 72 output lines and rejected 41 invalid inputs before recovery.
GCC ASan and UBSan passed the group program. The CLI engines matched ten more pandas results for 97 rows.
Including missing keys produced groups of sizes 3, 2, 1 and 1. Excluding them left 2 and 1.
The first group summed to 6 over two valid prices and averaged 3. The next group ignored one missing price.
Its maximum was 4. The empty price group kept a missing minimum.
An overflowing integer group returned F002. Incorrect group lengths and an inexact integer mean returned F009.

## Join contract

The [join fixture](../../../tests/language/frame_join.prpl) failed with E002 before registration.
Use the same hosted targets and dtype rules as grouping.
`join(left, right, how)` matches index labels. Keep the matching label on every emitted pair.
`merge(left, right, names, how)` matches one or more named columns. Give the result consecutive integer labels.
Both preserve duplicate multiplicity and align missing keys with missing keys. Reject incompatible dtypes and overlapping non-key names.

Inner and left joins walk the left input first. Right joins walk the right input first.
Outer joins append unmatched right rows after the left join. Keep input order among repeated matches.
Keep left column order and append right non-key columns. Supply absent values with clear validity bits.
Sort an index over the lookup side. Use equal ranges to count matches before materializing output.
Allow linear scratch space in both inputs plus space for output pairs, the result and its bitmaps.

### Join strategy check for 23.46

The original join always sorts the lookup rows and uses two binary searches per outer row.
Compare that plan with a forward merge on ordered inputs and a partitioned hash join on i64 keys.
Keep the hash candidate in the test harness. Make every implementation produce the same ordered source pairs.
Reject any difference in row count, missing matches, duplicate expansion or order.
Keep the original plan for unordered inputs. Use ordered merge only when both inputs pass an ascending order check.

Half of 32,768 left rows share one key. The 16,384 right rows include 16 copies of that key.
Measure pair construction separately from data projection. Keep ten shuffled trials and report all three times per trial.
Compare medians only after exact agreement. Check bounded small inputs against independent nested loops for each join direction.

Run `cargo test --locked --release -q -p prpl-vm --lib frame::join::strategies -- --nocapture --test-threads=1`.
Both [tests](../../../crates/prpl-vm/src/builtins_rt/frame/join/strategies.rs) passed on an AMD Ryzen 7 PRO 8840HS with rustc 1.96.0.
The deterministic fixture source SHA-256 is `a77fba89fefc7bceff420b08f6c47a833858548fd95ecb050956e4983f786aed`.
Each [trial](join.csv) returned the same 278,528 pairs. Timings include plan construction and pair allocation.
The whole comparison process peaked at 37,396 KiB on a separate replay. Other tests ran concurrently.

| Strategy | Minimum ms | Median ms | Maximum ms |
| --- | ---: | ---: | ---: |
| Two binary searches | 5.164 | 5.533 | 7.119 |
| Ordered merge | 0.852 | 0.924 | 1.233 |
| Hash with 16 partitions | 2.575 | 2.629 | 4.731 |

Use the ordered path on sorted inputs in both the VM and C runtime.
The hash comparison uses test code only. Timings cover sorted i64 keys on this CPU.
Both CLI join tests passed against pandas on four engines, including sorted duplicate and null keys.
The generated sorted join passed GCC ASan and UBSan.

### Duplicate matches for 23.38 and 23.39

The [join fixture](../../../tests/language/frame_join.prpl) produces four matches for two copies of each index label.
A two-by-three match gives six inner rows, seven on either one-sided join and eight on the outer join.
Check composite keys with nulls too. The pandas comparison uses 39 left and 31 right rows and compares ordered source pairs.
All eight hook tests passed, including the twelve join comparisons and four sanitized programs.
Chromium matched the same 82 output lines and rejected 47 bad calls before recovery.
Compiler SHA-256 was `82f73b3783c4e1ad007d75f732cbd5e24de51c3cd7327ba3238e50b4eeb98996`.
The fixture digest was `ce8b34070a120ae7c45c9cee3b84582358b72304cbe6f8ff48369cf0a95419b5`.
