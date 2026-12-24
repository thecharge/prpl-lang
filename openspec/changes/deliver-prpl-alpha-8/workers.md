# CPU budgets and array reductions

The [native pool](../../../crates/prpl-backend-c11/c_src/cap_pool.c) and HTTP workers share the [CPU limit](../../../crates/prpl-backend-c11/c_src/cpu_budget.c).
On Linux the runtime intersects the affinity mask, available CPU quota, worker setting and requested pool size.
A larger `PRPL_THREADS` used to override machine limits.
The [lesson](../../../docs/language/08-cap-concurrency.md) explains the opt-in startup trace, including unknown topology and logical CPUs.

## Execution

Run `PRPL_NO_CACHE=1 python3 -B benchmarks/workers/check.py path/to/prpl -v` on Linux with at least four permitted CPUs.
The [seven tests](../../../benchmarks/workers/check.py) passed locally.

* Linux reported 16 logical CPUs across eight cores. Socket, core and node rows matched `lscpu`.
* With only CPUs 0, 1 and 3 allowed, requesting 16 workers produced three. A limit of two produced two.
* A fixture mapped one socket to two nodes. Removing the topology files reported unknown nodes and preserved all seven outputs.
* The [pool test](../../../benchmarks/workers/pool.c) started and stopped the pool 32 times under Zig ThreadSanitizer.
  A barrier forced each worker to participate. Each of 224 positions was filled once.
* The [nested test](../../../benchmarks/workers/reduce.c) ran two array operations with two workers each. Four computations overlapped.
  The caller and joining workers restore their outer budget. These tests also passed under Zig ThreadSanitizer.
* The [public program](../../../benchmarks/workers/sum.prpl) returned `[32752.0]` on the VM and at each native width from one to four.
  It includes rounding cancellation. The reference uses the same specified tree.
* The test also checked quiet operation without tracing. Nine separate HTTP admission tests passed.

## Order and scope

Native floating sums split on powers of two above 4,096-element leaves.
For axes of at least 32,768 elements, an existing worker pool can share up to 64 subtrees.
The owner changes with the budget. The merge order depends only on the axis length.
The [array code](../../../crates/prpl-backend-c11/c_src/std_array_reduce.c) checks contiguous storage once per leaf.
Strided, packed and integer paths keep their original element handling.
Tests compared all bits across eight lengths, four widths and three operations.
They covered addition, squared deviations and inner products.

A startup observation does not establish residency. These results do not qualify NUMA placement, remote stealing, external BLAS or two physical sockets.

## Contiguous sum measurements

The [driver](../../../benchmarks/workers/measure.py) ran ten randomized pairs per configuration, including a serial control with each CPU mask.
The [raw results](../../../benchmarks/workers/qualified.json) keep all 100 times, host and input identities and process high-water readings.
It selected one permitted logical CPU per physical core. The host was shared with other work.
Each timed invocation summed 524,303 floating values 32 times. A separate Python tree verified the exact result.
Times exclude initialization and process startup. Peak RSS includes launcher overhead and reached 19,184 KiB for every configuration.

| Comparison | Paired serial median, ms | Tested median, ms | Tested range, ms |
| --- | ---: | ---: | ---: |
| Per-element indexing and bounds check | 28.992 | 56.821 | 54.831–58.485 |
| Pool width one | 27.901 | 28.166 | 27.402–30.333 |
| Pool width two | 29.190 | 15.685 | 15.200–16.399 |
| Pool width four | 29.632 | 9.556 | 8.281–14.948 |
| Pool width eight | 28.840 | 5.772 | 4.720–8.608 |

The serial control checked one storage interval for each leaf. The scalar comparison recomputed the slot and checked every index.
The difference includes both indexing and checking. Eight workers processed about 2.91 billion values per second in this repeated in-memory workload.

## Cancellation, recovery and replay

Two clean Linux release builds matched at `f3e73225caa13a85e78b4f497eeaeec4b290118b52636650313892b4763ce59b`.
All nine [worker checks](../../../benchmarks/workers/check.py) passed with that compiler.
The mutable packet loop fails at input four. Retrying in the same program returns all twenty results in order.
The VM and generated C under AddressSanitizer and UndefinedBehaviorSanitizer agreed.

The [nested test](../../../benchmarks/workers/cancel.c) caught a caller retaining worker identity after helping a queued job.
That could suppress cleanup registration. Only pool threads now set that flag on startup.
The four-thread run completed 256 nested cancellations and checked 8,192 ordered retry values.
It checked lane state, cleanup and shutdown under both the address and undefined behavior sanitizers and a separate thread sanitizer run.

The [recordings](../../../benchmarks/workers/execution.json) cover three slice inputs and five Linux worker runs.
Active inputs peaked at one, two and three for limits one, two and automatic with three threads available.
Input four finished before three under limit two in that build. The returned list matched the VM and independent checksums.
A fault at step three produced no partial list. The retry recording starts a fresh process.

Eight [capture checks](../../../tests/hooks/test_execution_capture.py) passed.
The [browser test](../../../web/test_replay.mjs) checked all recordings, source lines, steps and static tables.
It exercised keyboard control, reduced motion and disabled JavaScript at narrow and wide sizes.
Corrupt data made the evidence unavailable. Restoring it restored the replay.

The [memory update](memory.md) repeated these tests with release build `765ad1aa` and refreshed all recordings.
In this capture input two started before one finished under limit two. Five finished before four under automatic selection.
The measured peak counts and ordered checksums stayed the same.

## HTTP and trace recordings

[Request capture](../../../scripts/request_capture.py) used the same compiler and GCC on Linux.
Seven [requests](../../../benchmarks/workers/requests.json) returned matching VM and C11 status codes and JSON on loopback.
Two searches logged their limits inside the handler span. Four bad inputs returned 400.
The nullable note returned 201. Three pipeline runs returned 6325, 1290 and 1275.
Each trace had a program, one pipeline and two distinct child calls in that order of ancestry.
The field and trace lesson tests passed. Fourteen capture checks and all 26 browser cases passed.
These are local recordings. They do not measure throughput or external trace delivery.

## Distributed calls and keyboard access

[Stage capture](../../../scripts/stage_capture.py) ran the scanner and coordinator as separate Linux processes over loopback TCP.
The [calls](../../../benchmarks/workers/stages.json) sent 28 and 27 bytes, counted two and one errors and saved 12 and 11.
VM resume ran the top-level code again before calling the function with that state. It returned 14 and 12.
The guide commands also passed with the release candidate on port 9001.

Seventeen capture tests passed. Browser checks matched all 28 recordings to static tables at 320, 390 and 1440 pixels.
They exercised forward and reverse keyboard controls, disabled scripting, reduced motion and corrupt data recovery.
The [benchmark tests](../../../web/test_stage_reports.mjs) compared 24 scan pairs and ten grep pairs to both historical reports.
Each pair passed parent, timestamp, payload and node checks. Both explorers recovered after missing or changed data.
The scan excludes two enclosing spans and chunk zero. The program and its first worker reused one span ID.
No historical data changed. Neither this check nor the loopback example qualifies a multi-host deployment.

## Guide review and compiler refresh

The [guide inventory](../../../scripts/guide_figures.json) identifies the question and source inputs for each of eight diagrams.
The [renderer](../../../scripts/guide_figures.py) rejects unregistered images, animations and diagrams, changed data and missing sources.
Removed the speculative memory simulation and unused architecture drawing. The book now points to measured storage runs.
The examples gallery retains its five linked runnable programs. Benchmark charts remain separate from guide illustrations.
The [browser checks](../../../web/test_guide_figures.mjs) verified eight diagrams, corrupt input and restoration.
Without JavaScript the five hardware rows and eight processor lessons all distinguish unavailable physical measurements.

Two independent local Linux builds matched at `9dad2d5c201f8f808062e88e3776c0a39284cb10ccb3cfcd05777fc1bb75ef4e`.
Their archives matched at `e934683498c2830c1e2a8b6db742d35f3b905407e9fe2292ac8b9ec0cfb31fbd`.
The installation, gateway, station, buffer and starter checks passed with the existing alpha.7 version.
The compiler spelling checks originally reported 252 issues. Added reviewed words and negative controls for near misses.
The offline dictionary tests, setting inventory and native and browser spelling checks passed.

All 28 recordings were regenerated with that compiler. All five scalar paths passed 816 cases each.
Twenty capture tests include matching compiler identities, diagram integrity and an exact comparison with the printed trace table.
The new fault happened at step five. The other lane finished input three after that event.
Each worker count matched its prior peak. The guide now asks readers to inspect the recorded order.
The 14 candidate command tests, browser form, keyboard and table tests, 34 historical pairs and ten Chrome journeys passed.
The site regenerated with zero drift or broken links. Physical boards, GPU measurements and learner sessions remain separate.

## Partition scratch and stalled queues (36.7 and 36.9)

The [fixed-point scanner](../../../crates/prpl-backend-c11/c_src/std_frame_fixed.c) charges both map arrays to the caller.
The worker that scans the partition clears its index and fills only occupied entries. The caller clears the merge index separately.
Under the [Linux memory policy](https://docs.kernel.org/admin-guide/mm/numa_memory_policy.html), first touch can influence placement of new pages.
The [node observation](https://man7.org/linux/man-pages/man2/getcpu.2.html) identifies the worker at that moment.
It cannot establish residency of recycled pages. Physical traffic on two sockets remains open.

The [queue](../../../crates/prpl-backend-c11/c_src/shared_chunks.c) covers up to 64 independent partial results.
The first item stays with its lane. An idle lane claims pending items atomically, starting on its own node.
After 250 microseconds of queue age it may also help a different node. That is a policy choice pending physical comparison.
Missing labels allow shared work immediately. No thread waits for topology discovery.
Larger jobs keep the pool's strided assignment. HTTP requests never enter these queues.

The [stall fixture](../../../benchmarks/workers/locality.c) held the first lane until the second finished.
With matching, different and unknown labels, the helper took exactly 31 pending indices each time.
All 63 squares appeared once per run. Counts zero through 65 passed after releasing the stall.
The first 16 scratch indexes were cleared on scanning threads with a known node.
Another 16 started with invalid entries and an unknown node. Both runs recovered all 32,768 values.
GCC ASan and UBSan and Zig TSan passed. Only the labels were simulated.

Run `python3 -B benchmarks/workers/check.py path/to/prpl -v`. All ten checks passed with compiler
`e7715b75a74e2d05b319775651362e0d04bbbe0c3096324d8dfa262985fd80c3`.
Nested reductions reached four workers and all 96 scalar comparisons agreed bitwise.
The ten-million-row station replay in `target/etl.IeKlyo9M` matched the eight-worker and sixteen-worker checksums under ASan and UBSan.
The short TSan replay matched the VM. The same scheduler also passed the 28 recorded lessons and 816 scalar cases on five engines.

## Optional CPU matrix provider contract

Use the [BLIS 0.9.0 local runtime](https://github.com/flame/blis/blob/0.9.0/docs/Multithreading.md) through the typed expert API.
Keep this build opt-in on Linux x86-64. The ordinary build needs no extra library.
Assign each call one thread. Divide rows through the existing pool, including nested work.
Count all thread creation in the statically linked test even when the external environment requests more threads.
Reject dispatch under a memory limit because the provider controls its packing workspace.

Require contiguous binary64 matrices with dimensions at most 4,096. Check integral entries with magnitude at most 2²⁰.
Then the sum of absolute products stays within 2⁵², so each product and every partial sum is exact.
Keep the original positive zero and require nearest rounding. Compare every output bit with the portable product.
Other inputs keep the portable implementation. Qualifying concurrency does not enable automatic selection.

## Optional CPU matrix provider results (36.6)

[Delivery replay](../../../scripts/verify_blis.sh) used the Ubuntu amd64 BLIS pthread development archive 0.9.0-1.
The SHA-256 was `0da041cdf4bc0faf8823782e71feb6e80ba19b121dc202ee9b25a250ded9d8b8`.
No system install or redistribution was required. The [example](../../../benchmarks/workers/product.prpl) ran on the VM and generated C.
Both returned 3,201 values with 17 at either end. The fractional fallback returned 2.5.

The [provider](../../../crates/prpl-backend-c11/c_src/std_array_product.c) uses `PRPL_ENABLE_BLIS` with the tree engine.
The [probe](../../../benchmarks/workers/blas.c) interposed the BLIS entry and pthread creation in a static library link.
With `BLIS_NUM_THREADS=16` and pool limits 1, 2 and 4, each call used one library thread.
Observed peaks were 1, 2 and 4. Additional thread counts were 0, 1 and 3.
These results held for both one and two outer jobs. Each job split 97 rows into 32, 32, 32 and 1.
All outputs matched scalar bits. A private copy requesting two threads per call stopped with status 77.
The restored version passed ASan and UBSan around the prebuilt library. This does not instrument the vendor archive.
Budget, stride, nonfinite value, rounding mode and range controls all rejected dispatch before a successful retry.
See `target/blis.hAz6XzPR` and debug compiler `d7425249cda39c7c8048bf53ac7ea09153e0ed976f58ea8a87b18f11757d146b`.

## Faults and admission after gateway changes (10.20 and 38.34)

The [gateway admission fixture](../../../tests/hooks/test_memory_contracts.py) lacked read access after the gateway added a file input.
All three builds stopped at E015 on line 266. Each now checks the denial and absence of C output first.
Granting read access then builds the unchanged gateway and runs the allocation hooks under ASan and UBSan.
The full eleven-test suite passed on the updated debug build. Tree, slab and fixed slab all rejected an oversized allocation before acquisition.

The [SIMD lesson](../../../tests/hooks/test_array_simd.py) failed with GCC 13.3 and `-Werror=stringop-overflow`.
In an optimized program without handlers, GCC saw a zero-sized jump buffer through the global frame pointer.
The runtime now passes the selected frame into the [jump helper](../../../crates/prpl-backend-c11/c_src/rt_core.c).
The strict lesson, eight array checks and ten worker checks passed, including 256 nested cancellations and 8,192 ordered retry results.
The [execution recordings](../../../benchmarks/workers/execution.json) and printed trace table were refreshed together.
All 28 recordings and five sets of 816 scalar cases passed with compiler
`04aa718df5caf07fc4b9f536c395aa257eea64123f0964790b3958380d8bb0ba`.
The twenty recording tests, three math evidence checks and both browser replays passed.

## Signed product timing rule

Measure each length at both 64-byte alignment and offsets one and three. Keep all ten randomized rounds.
Use one CPU and the same inputs per round. Time the dispatcher, GCC vectorization and each eligible intrinsic independently.
Compare each proposed specialization to the alternative with the fastest median in that cell.
For each paired speed ratio divide the baseline duration by the candidate duration.
Require a median of at least 1.10. Require a positive improvement at the second smallest ratio.
For ten independent pairs the one-sided sign test gives probability 11/1024 for at most one win under a fair null.
This conservative bound covers at least 95 percent for one fixed comparison. It cannot certify a search across many cells.
Reject missing cells, mismatched outputs and measurements with invalid durations. An isolated timing cannot enable a kernel.

## Linux x86-64 kernel boundary (38.5 and 38.9–10)

The [internal ABI](../../../crates/prpl-backend-c11/c_src/packed_product.c) takes two borrowed byte pointers and a signed 64-bit length.
Inputs require one-byte alignment. The result is a signed 64-bit value. Each specialized entry must match the same function type.
The [adapter](../../../crates/prpl-backend-c11/c_src/std_array_product.c) checks both single-axis spans before forming pointers.
The [fixture](../../../tests/hooks/product_abi.c) preserved its sentinel for ten invalid layouts, including a negative stride and overflowing offset.
One- and three-byte offsets then produced 2,113,536 for 129 pairs of −128. ASan and UBSan passed.

The [debugger test](../../../tests/hooks/product_frames.gdb) follows the [System V AMD64 calling convention](https://gitlab.com/x86-psABIs/x86-64-ABI/-/blob/master/x86-64-ABI/low-level-sys-info.tex).
GCC 13.3 used O3 with frame pointers omitted, inlining and sibling calls disabled and asynchronous unwind tables enabled.
Both dispatcher and VNNI kernel entered with RSP congruent to eight modulo sixteen.
The return stack, RBX, RBP and R12 through R15 matched. GDB recovered the saved registers inside `vpdpbusd`.
It unwound through `pv_signed_product` and `pv_packed_vector_dot` to `main`. Only the valid layout reached those two measured entries.
The nine array tests, 1,560 protected layouts per variant and fourteen standalone Chromium array programs passed.
The Arm targets passed compilation and inspection. The browser comparison passed 408 cases per build.

## Signed product results (38.1, 38.7–8 and 38.31)

The [raw profile](../../../benchmarks/products/profile.json) includes 1,440 timings, output values, order, digests and extracted assembly.
Run `python3 -B benchmarks/products/paired.py path/to/prpl result.json path/to/llvm-mca` on a compatible Linux x86-64 host.
The host was an AMD Ryzen 7 PRO 8840HS. GCC used one allowed CPU. The process reported 18,740 KiB peak RSS.
GCC's independent host-vectorized object used `-march=native`. The other functions used target attributes and disabled automatic vectorization.

| Bytes | Offsets | AVX2 ns | AVX-512 ns | VNNI ns | Dispatch ns |
| ---: | --- | ---: | ---: | ---: | ---: |
| 64 | 0 and 0 | 3.47 | 2.56 | 3.07 | 4.47 |
| 4096 | 0 and 0 | 79.56 | 70.25 | 44.63 | 45.20 |
| 4096 | 1 and 3 | 79.01 | 68.94 | 72.85 | 73.79 |
| 4097 | 0 and 0 | 79.01 | 71.27 | 45.36 | 46.72 |
| 4097 | 1 and 3 | 78.10 | 70.48 | 72.87 | 73.36 |
| 65537 | 1 and 3 | 1273.93 | 1118.22 | 1189.59 | 1196.20 |

The kernel-specific perf executable was unavailable.
[LLVM MCA](https://llvm.org/docs/CommandGuide/llvm-mca.html) 18.1.3 modeled each hot loop for 100 iterations on znver4.
It identified sign-extension loads (`vpmovsxbw`) competing for execution resources in both multiply-add loops.
The VNNI dependency path included `vpxord` and `vpsadbw` for the signed correction alongside `vpdpbusd`.
These are modeled limitations. The measured difference between aligned and unaligned buffers remains separate.

Only the existing AVX-512 intrinsic cleared the threshold for lengths 33, 64 and 65 at both alignments.
The large VNNI penalty follows input placement even at fixed length. Short calls also include dispatch overhead.
Neither establishes a missing instruction sequence that merits assembly. No handwritten kernel or new automatic route qualifies here.
All candidates failed the full-range test in two runs. The [four controls](../../../benchmarks/products/test_paired.py) rejected a single slow cell,
an uncertain improvement, invalid durations, missing trials, repeated trials and changed answers.
Revisit the short-vector route only with application measurements. The fastest approved external library comparison remains open.

## Matrix profiling contract

Compare packing alone, arithmetic using prepacked panels, combined panels and the full operation.
Use ten randomized rounds at each shape with the same binary64 inputs and one thread.
Preserve separate multiply and add rounding. Check all outputs against the ordered scalar implementation.
Report workspace separately for prepacking. Timings for separate loops need not add to the combined time.

## Matrix profile (38.2)

[All 350 measurements](../../../benchmarks/products/panels.json) came from the [Linux BLIS replay](../../../scripts/verify_blis.sh).
On one Ryzen 7 PRO 8840HS core, GCC 13.3 used O3 with contraction disabled.
The [probe](../../../benchmarks/products/panels.c) checked every output bit before measurement.
The input matrices used offset views and integer-valued binary64 samples. The process peaked at 18,852 KiB.

| Rows × inner × columns | Prepacked bytes | Pack ns | Multiply ns | Combined ns | Full panel operation ns | BLIS adapter ns |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 × 128 × 128 | 131072 | 2562 | 7469 | 12183 | 11926 | 19179 |
| 4 × 4 × 4 | 4096 | 14 | 37 | 58 | 480 | 389 |
| 16 × 16 × 16 | 4096 | 40 | 1800 | 1876 | 2296 | 1102 |
| 31 × 83 × 47 | 36864 | 561 | 53093 | 55219 | 71805 | 11904 |
| 64 × 64 × 64 | 32768 | 592 | 117063 | 118727 | 118234 | 18917 |
| 128 × 128 × 128 | 131072 | 2683 | 947654 | 953577 | 951893 | 124763 |
| 128 × 128 × 1 | 16384 | 355 | 11420 | 11819 | 12202 | 19578 |

These are median nanoseconds. Only the full operation includes descriptor checks, allocation and rewind.
The BLIS adapter includes its own exactness scan and writes a preallocated output. Compare it with the combined panel column.
The 4-square case spent most time outside the kernel. A single row provided little reuse of each packed panel.
With one column, arithmetic still dominated. Prepacking all panels saved little on the larger squares.
The 31-row case also showed material full-operation overhead. Keep the 4,096-byte reusable panel by default.
BLIS won on larger square integral samples and lost on the two skinny cases.
These results cannot justify replacing general binary64 multiplication with a regrouped sum.
