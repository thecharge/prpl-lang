# Memory contracts, allocator cost and service traffic

[Acceptance suite](acceptance-suite.md) · [Decision](beta-readiness.md) · [Exact fixtures](replay.md)

Three questions need separate answers. Did the program compute the right value? Which allocator actually ran?
What happened when the program ran out of space?

## Configuration and execution

I copied [06_memory_backends](../../../../examples/06_memory_backends/) into nine independent directories.
Each ran six commands against the packaged Linux compiler. See [all 54 results](memory.csv).
The independent answer is 20 × 21 × 41 ÷ 6 = 2,870.

| Change to the original example | Check, VM, build and native run | Profile by package and slots |
| --- | --- | --- |
| Allow all four backends. Set preferred and cluster backend to each in turn. | All four configurations passed. Both engines printed 2870 each time. | Each named the requested setting. |
| Select fixed_slab with only tree and slab supported. | All passed. Expected E049. | Both passed. |
| Select disk spill with package policy forbid. | All passed. Expected E049. | Both passed. |
| Misspell slab as tre. | All four rejected with E045. | Both ran successfully. |
| Omit the required zero-storage budget. | All four rejected with E045. | Both ran successfully. |
| Reduce slab budget from 64MB to 1KB. | All passed. | Both showed a 65,536-byte estimate against 1,024 bytes. |

All four supported builds had the same SHA-256, starting `124bc2d82a2c`.
Identical code can select different allocators at runtime. A digest alone cannot establish selection.
This example sums squares. It needs a second workload with observable allocation, transfer and reclamation.

The [compatibility check](../../../../crates/prpl-pkg/src/contracts.rs#L114) explicitly handles both conflicts.
The [CLI boundary check](../../../../crates/prpl-cli/src/commands_core.rs#L191) receives an empty map.
The [profile code](../../../../crates/prpl-cli/src/commands_pkg_ops.rs#L408) derives peaks and rounds the slab figure.
Its [slot summary](../../../../crates/prpl-cli/src/commands_pkg_ops.rs#L481) builds a simulated allocator.
The tiny-budget result is an estimate. It does not show a measured 64 KiB allocation.

**Alpha exit for gap 29.** Validate the resolved owner graph before each execution path, including profiles and tests.
Use an allocation marker per owner and record selected backend, size class, live bytes, spill events and frees.
Check each against independently counted operations and host memory measurements. Label estimates explicitly.

## Allocator cost

I called the C11 runtime directly with GCC 13.3.0 at `-O2`. See the [allocator source fixture](replay.md#allocator).
Each round performed 2,000 batches of 64 allocations, writes and reads. Each batch ended with reset or region release.
I alternated order on CPU 10. The checksum was 4,928,000 in all 132 rounds.

| Payload | Tree median [Q1–Q3] ns per operation | Slab median [Q1–Q3] ns per operation |
| --- | --- | --- |
| 16 bytes | 18.89 [18.68–19.39] | 51.25 [50.75–51.95] |
| 64 bytes | 20.14 [20.02–20.48] | 51.13 [50.65–53.14] |
| 256 bytes | 22.17 [21.94–22.52] | 53.46 [52.76–55.49] |

[Raw timings](alloc.csv) include round zero. The table excludes that warm-up and uses 21 rounds per cell.
Divide elapsed nanoseconds by 128,000. Quartiles use inclusive interpolation throughout this report.
The slab API tracks slots and copies through a separate read call. Tree uses pointers and potentially optimized copies.
These costs characterize the two paths under low pressure. They cannot rank whole applications or establish fixed-slab performance.

## Pressure and reset

I used a 256-byte slab budget, two regions and a 256-byte payload filled with byte 42.
The first region paused before the second allocation, except in the active control.
I read the first payload back and checked every byte. Region frees returned the live counter to zero.

| First region or environment | Second slot | Live bytes before and after read | Spills / reloads |
| --- | --- | --- | --- |
| Paused, spill allowed | 1 | 256 → 512 | 1 / 1 |
| Isolated owner forbids spill | −1 | 256 → 256 | 0 / 0 |
| Pinned | −1 | 256 → 256 | 0 / 0 |
| Active | −1 | 256 → 256 | 0 / 0 |
| No backing file | −1 | 256 → 256 | 0 / 0 |

All five reads preserved data. The no-spill slot was entirely zero after release.
Auto selection returned tree for short lifetimes at 255, 256 and 257 bytes.
Long lifetimes selected slab, slab and tree respectively.

**Gap 30.** The [reload loop](../../../../runtime/c11/prpl_slab.c#L257) adds resident class bytes without first reserving space.
The counter doubled beyond budget. This is a runtime accounting measurement, separate from process RSS.
Evict eligible data or return a typed refusal before making the region resident. Check repeated touches and interrupted reads.
Measure p99 and p99.9 pause against the configured budget over at least 100,000 pressure events.

**Gap 31.** Twenty identical tree batches allocated 1,024 blocks of 256 bytes each.
Each recorded 262,144 used bytes. Page counts reached 4, 31 and 61 at batches 1, 10 and 20.
[Allocation](../../../../runtime/c11/prpl_tree.c#L63) considers the head page. [Reset](../../../../runtime/c11/prpl_tree.c#L113) walks every retained page.
[Adoption](../../../../runtime/c11/prpl_tree.c#L92) already splices lists directly. Preserve that behavior.
Reuse or return empty pages and separate reclamation cost from mandatory wiping.
Check for a plateau after warm-up and measure reset work as page counts grow. Final free still ran.
This reproduces retention inside a reusable region. It does not establish a process leak after destruction.

## Bounded collections

I pushed sequential integers into a native ring of capacity 100 and read the resulting list.
All 48 executions returned length 100, first value N−100 and last value N−1.
[Measurements](rings.csv) include one warm-up per size and eleven timed runs.

| Pushes | Median elapsed ms [Q1–Q3] | Peak KiB reported by GNU time |
| --- | --- | --- |
| 1,000 | 2.069 [1.886–2.232] | 264 |
| 100,000 | 2.968 [2.823–3.217] | 264 |
| 1,000,000 | 10.713 [9.773–11.786] | 264 |
| 5,000,000 | 42.823 [41.631–43.208] | 264 |

This is a good bounded-memory example for the website. Show the data, capacity and output beside the graph.
The clock includes launching GNU time and the executable. RSS resolution can hide small changes.
The million-push VM run hit F006. Keep the default step budget visible and compare matched limits separately.

## Live HTTP server

I ran [http_api_service](../../../../examples/http_api_service/main.prpl) on loopback with two PRPL engines and a Go 1.26.1 reference.
All **5,418 responses** matched the expected status, JSON content type and complete decoded object.
The test exercised TCP and actual request handling. It does not cover outbound PRPL calls, HTTPS or persistent database writes.

| Engine | Timed requests | Median µs | Q1–Q3 µs | p95 µs |
| --- | --- | --- | --- | --- |
| PRPL native | 1,800 | 366.397 | 264.776–496.863 | 739.368 |
| PRPL VM | 1,800 | 372.370 | 270.369–505.959 | 701.406 |
| Go net/http | 1,800 | 500.236 | 394.131–633.867 | 896.625 |

I ran all six engine orders. Each server received one warm-up and 300 timed requests, then stopped.
Each sample used a new connection. Each engine served 600 timed requests per route.
The [raw observations](traffic.csv) include warm-ups at index zero. The p95 uses nearest rank.

Client and server shared CPU 10. The clock spans connection creation through response read and close.
I checked the JSON after stopping the clock. Bodies match semantically. Headers and serialization costs can differ.
The client waited for each reply. This measures a local sequential experience.
A preliminary two-engine run gave medians of 462 and 689 µs for native and VM.
Limit speed claims to the tested configuration. Other hardware may help explain variation if available. Only the balanced comparison enters the table.
For beta add independent arrival schedules, saturated load, slow consumers, partial bodies, cancellation, connection reuse and restart.
Count lost requests and resource leaks before comparing throughput.
