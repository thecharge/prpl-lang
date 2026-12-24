# Memory contracts, ownership and ingestion

These checks use the local alpha.8 development compiler. The CLI still carries the alpha.7 version.
The [memory suite](../../../tests/hooks/test_memory_contracts.py) runs against a supplied candidate in temporary projects.

## Large responses

The original edge test sent one MiB of JSON and returned a short summary.
The [new workload](../../../benchmarks/wasm_edge/replies.prpl) emits one MiB per reply. Each ticket distinguishes its position.
The [Linux checker](../../../benchmarks/wasm_edge/replies.py) reads each response in halves from a single process per engine.
The [browser checker](../../../benchmarks/wasm_edge/replies.mjs) compares complete strings in a single Chromium module.
All three paths matched all 104,857,600 bytes. The [report](../../../benchmarks/wasm_edge/replies.json) includes all samples and input identities.

| Execution | Observation |
| --- | --- |
| Previous Linux VM, compiler `33c8e4d6` | 136,080 KiB high water. The checker rejected it. |
| Linux VM, compiler `4c4db3e5` | 33,020 KiB high water. Samples two through 100 were identical. |
| Linux C11 | 4,384 KiB high water. |
| Chromium 156.0.8078.47 | 149 WebAssembly pages from request ten through 100. |

The CLI streams output from print, logs and regex searches. The embedding API still captures stdout by default.
Tests cover short writes, faults, early exits and Unicode output. The memory checks reject incomplete, over-budget and growing series.
The existing input check also passed 100 sanitized C11 requests.
Run `PRPL=path/to/prpl bash benchmarks/wasm_edge/run.sh` to repeat both workloads.

## Eight concurrent regex workers

The [comparison](../../../benchmarks/regex_cache/README.md) replaces only the cache and match routine in one generated program.
The [results](../../../benchmarks/regex_cache/qualified.json) separate retained objects from process RSS.

| Retained bytes across eight lanes | Alpha.7 | Candidate |
| --- | ---: | ---: |
| One shared expression | 12,637,216 | 100,902 |
| All 16 slots full | 12,637,216 | 1,579,782 |
| Separate execution scratch | 196,640 | 196,640 |

The first successful short pattern stays immutable and uses atomic publication. Other slots remain immutable while pinned.
The lock protects replacement and reader counts. Compilation and matching run outside it.
The hosted cache stores rejected short patterns without retaining a program. Long keys and a fully pinned cache use temporary storage.
Tests included concurrent replacement, reuse, invalid patterns, case differences, full occupancy and a 399-byte key.
ASan, UBSan and Zig ThreadSanitizer passed. GCC ThreadSanitizer failed to initialize on this host.
Zig initially removed test setup inside assertions. The probe now executes every check independently of the assertion mode.
The PRPL output matched across VM, C11 and LLVM.

The [first station trial](../../../benchmarks/regex_cache/locked.json) increased median time from 13.486 to 14.499 seconds.
The [immutable-slot trial](../../../benchmarks/regex_cache/etl.json) reduced median RSS from 21,828 to 9,346 KiB.
Median time changed from 13.808 to 13.576 seconds. Baseline times ranged from 11.823 to 16.087 seconds.
Candidate times ranged from 11.761 to 18.483 seconds. These results support a memory improvement.
Timing varied too much to attribute a speedup to the cache.
Both runs used the original station parser. The [new byte parser](stations.md) has a separate benchmark.

## Settings and attribution

The [VM counter test](../../../crates/prpl-vm/tests/vm_core_and_sim.rs) now checks an exact refusal followed by a successful retry.
Only the 19-byte budget string is charged after rejecting a 40-byte string under 32 bytes.
The old test expected a rejected allocation to count. The successful 64-byte retry brings cumulative charges to 94 bytes.

The nine configurations from the [beta matrix](../deliver-prpl-beta/review/runtime-bench.md) produced 20 failures before repair.
All 72 combinations now pass across check, VM run, build, native run, three profile modes and VM test.
An incompatible fixed slab or forbidden spill reports E049. A misspelling or missing mandatory budget reports E045.
Ten more invalid engine flag combinations fail before producing an executable.
The 1 KiB sum of squares fits. A separate 5,000-element list fails with F008 outside a memory boundary.
Increasing the environment budget cannot expand the compiled ceiling.

VM profiles now report the owner selected for each charging function.
The mixed test charges 96 bytes each to tree and slab, with a combined peak of 192 bytes.
Repeating an 800-integer allocation 10,000 times charged 64,160,000 bytes.
The peak was 6,416 bytes. No live units remained.
This passed for tree, slab, fixed slab and auto. VM units represent 16 bytes of logical occupancy.
They cannot establish physical pinning, spill volume or process memory.

## Native owners and slots

The two clean Linux builds matched at `765ad1aa7961fcb43c0aada4c928bed0317be47a3533043cd646ae2853e230f2`.
All eleven memory tests passed on that release build. All nine worker tests passed too.
The [mixed probe](../../../tests/hooks/package_arenas.c) inspected the actual cursor capacities and checked separate storage under ASan and UBSan.
It tested both directions of tree with slab and tree with fixed slab.
The root package initially rejected fixed slab with E049. Declaring support allowed that pairing.
A 256-byte child failed before a subsequent list returned 81 at index nine.
Resuming a generator returned six items across three lists. VM, C11, optimized C11 and LLVM printed `-1 81 6`.
Each cursor recovered its position after another 190,000 bytes per package. The arenas released every unit at shutdown.

The native profiler accepts `--native --slots --json`. Only slot profiles enable the atomic arena counters.
The stream reader also recovered the span attributes for packages without file-write permission.
The [admission probe](../../../tests/hooks/arena_pressure.c) checked refusal, partial rewind, retry and 10,000 child adoptions.
Those adoptions accounted for 2,560,000 acquired and released 16-byte units. Ownership transfer charged no additional units.
The mixed-package breakdown counts aligned arena reservations. External payloads, spare capacity, disk operations and process RSS remain separate.
Uniform builds retain the single-engine fast path and report aggregate slots.

The [recordings](../../../benchmarks/workers/execution.json) compare tree, slab, fixed slab and heap across two Ring capacities.
The [probe](../../../benchmarks/workers/storage.c) recorded Ring positions, Board changes and actual live units.
Both capacities returned the Board value 10 after a pop. A two-position Ring evicted 10 and peaked at 87 units.
Three positions retained the first value and peaked at 92. All eight results agreed with the VM and independent queue.
The default VM served as the heap output reference. The native CLI matched the GCC arena counters in every run.
Eleven recording checks and the browser replay passed, including replaced slots, keyboard input, reduced motion and disabled scripting.

The standalone `test_pressure.c` command in the [guide](../../../docs/guides/memory-and-cluster.md) passed.
It recorded 200,001 pause samples over 100,000 reads, with p99 of 1,162 ns and a maximum of 35,527 ns.
Only that separate runtime test exercises actual disk spill.

The [C11 probe](../../../tests/hooks/arena_pressure.c) includes generated gateway code without starting a server.
The GNU linker counts malloc and mmap calls under AddressSanitizer and UndefinedBehaviorSanitizer.
Tree, slab and fixed slab rejected a 48-byte aligned request under a 32-byte parent before either call.
Counters stayed unchanged. A subsequent 32-byte request succeeded.
The generated tree runtime adopted and reset one 4 KiB child 10,000 times.
Each iteration checked the payload, zeroed reuse, one spare page and no further acquisitions.
The first alignment test accepted an overflowing request on all three engines.
All rejected the largest 15 sizes through both allocator entry points after repair.
Across 1,000 board deletions per engine, the long key and nested value released their exact storage charges.
A neighboring record stayed readable. VM weak references verified release for all four board policies.

## Standalone C runtime

The [pressure replay](../../../runtime/c11/test_pressure.c) uses private spill files and independent counters.
Each of 10,000 batches filled four pages and reset to one. Adoption transferred the charge and preserved the wipe requirement.
A short read at byte 257 originally left one slot resident. The repaired reader commits the region after every slot arrives.
Retrying after restoration returned both values. Mixed pinned, forbidden, active and diskless regions refused eviction.

Across 100,000 alternating reads the live charge stayed at 272 bytes, including a 16-byte pin.
The two movable slots accounted for 512 bytes including cold storage. Every returned byte matched.
The probe sorted each sampled 128-event window independently and checked the maximum across 200,001 samples.

| Linux run | Overall p99 in ns | Overall p99.9 in ns | Maximum in ns |
| --- | ---: | ---: | ---: |
| GCC optimized | 2,444 | 6,673 | 322,510 |
| Address and undefined behavior sanitizers | 3,105 | 17,353 | 61,967 |

These are local observations. The runtime reports rolling percentiles.
The separate C runtime suite passed under Zig optimization, address and undefined behavior sanitizers, and ThreadSanitizer.
These checks do not establish physical spill behavior for generated PRPL programs.

The cancellation test freed 10,000 cold child regions and compacted a live parent allocation each time.
Stale handles stayed invalid after reuse. Exhausted generations retired. Handle validity ends with that allocator instance.
The VM now unwinds interrupted waves, including step faults between rounds.
The three VM policies passed at all eight interruption points, preserving the parent budget and yield buffer.

## Input boundaries

The [scanner checks](../../../tests/hooks/test_chunk_records.py) reproduced 13 failures before the repair.
All six tests passed in the VM, native code and instrumented C11.
The oracle decodes with Python JSON and encodes the complete value as strict UTF-8.
It covers 51 inputs including malformed surrogate pairs, projected values, keys and ignored fields.

NDJSON runs checked exact bytes, lines, match count and latency sum against the input.
First-row sizes cover 262,143 through 262,146 bytes, 524,288 bytes and 1,048,576 bytes.
The two-match fixtures return 502. Other cases split four-byte characters, include CRLF or omit the last line ending.
The reader permits a record through 4 MiB including its terminator. Oversize input reports its starting byte.
An empty file succeeds. A missing file fails before any totals.

## Execution lessons and follow-up

The [memory guide](../../../docs/guides/memory-and-cluster.md) runs its own source and settings through the suite.
The first budget rejects a 500-element range. The retry returns 500 and releases all 251 units.
The JSONL example returns 100.50 after parsing another order. Both engines passed with tree and slab.
The page also explains the difference between the budget, VM charges and Linux process memory.

All 67 example main files check. Both jq tests pass on VM and C11.
The package linker distinguishes siblings exporting separate main functions. Five import regressions passed.
A helper reachable outside a boundary still triggers E046. All 112 checker tests passed.
The differential replay after the engine flag checks passed all 167 conformance cases.
Replay these after the remaining runtime changes.
