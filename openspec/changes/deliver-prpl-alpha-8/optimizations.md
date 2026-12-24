# Optimization decisions and comparisons

Alpha.8 covers R1–R36, including a working shared embedded stack and a compiler-reported bound. The [resolution register](resolution.md) maps the IDs to checks.
Resolve incorrect results before using elapsed time for acceptance. Keep the unoptimized implementation as an independently exercised comparison.
Use the release CLI with checksum verification for the baseline. Compare PRPL revisions and use ripgrep for the search target.

## Work order

Follow the [nine-stage gates](combined-review.md#stage-order-and-acceptance).
Install R1 and R21 in the Trust stage. Enforce checked writes and close correctness gates before accepting storage results.
In stage 7 verify R31 including R25, ownership for R20 and R11, experimental block growth and range storage (R24, R17),
columns, short text and dictionaries (R22, R23, R32), last-use reuse (R28), fixed plans (R33) and final charges (R9).
In stage 8 isolate reuse and invariant placement (R26, R27), matched column queries (R34), checked replay (R35),
alternation and frequent first-byte searches (R10, R12) and simple mutual tail calls (C10).
Verify each change before combining it with the next. Stage 9 covers R29, R30, R36 and R19.

## Evidence rules

Measure retained collection construction with [the execution runner](../../../benchmarks/collection_growth/capture.py).
Its programs check every inserted value and the final length. Use repeated observations on the same host.
The timed native process includes verification and excludes compilation. VM process time includes loading and checking.
Use decimal MB for the requested upper limits. For every adjacent size pair require peak memory at the larger size to be at most 2.5 times the smaller peak.
Report process memory and allocation measurements separately. Count a missing sample or an incorrect value as a failed comparison.
The released native `mem.peak()` reads the process high-water mark. The VM uses logical charges there.
The alpha.7 native profiler has no slot receipts. Preserve that absence. Require the candidate profiler to reconcile peak, acquired, released and remaining slots.
Check extra backing capacity independently where arena counts omit it.

## Compiler decisions

PIR optimization currently calls the verifier, a scalar inliner, folding, bounds and stack analyses and stream fusion.
Analysis counts alone cannot demonstrate changed execution. Require observable invocation and allocation counts for R26–28.
Resolve calls by their checked binding. A name match cannot establish purity. Require explicit coverage of the builtin catalog.
Treat unresolved calls, external interfaces and access to mutable or observable state as barriers.
Pure arithmetic can still fault. Reuse the result only after the first successful evaluation on the same path.
For a loop, preserve zero iterations and skipped branches by deferring computation until the original evaluation is reached.
Include nested comprehensions, generators, early exits and ordered side effects.
Reuse a list only when the callback, element layout, captures and all possible later reads permit it.
Exercise aliases through records, closures and parallel workers.

Compare VM behavior with the PIR consumers and both native modes.
For embedded and WebAssembly, check linked size, fixed budgets and the actual available execution environment.
Report the selected path for LLVM, Cranelift and GPU. Distinguish direct execution, translation, refusal and actual hardware evidence.
A backend that does not consume optimized PIR needs its own behavior checks.
Preserve the line and code of arithmetic and index errors, ordered output and cleanup.
An optimization that can exhaust a previously sufficient budget fails.

## Binary size decisions

Keep the existing default. Measure a separate small binary option with GCC and Clang using identical inputs and stripping.
Test case table equivalence for every Unicode scalar and context-sensitive strings. The reported 12 KB table is an estimate.
Evaluate instruction outlining as a follow-up to size mode. The supplied result suggests a modest incremental win on Clang.
Keep identical code folding and link-time optimization out of the default on the supplied size evidence.
Check these decisions with paired local builds before closing 1.84. Record unsupported flags and linker availability.
No estimate or supplied speedup closes a local measurement.

## R20 and R21 · Reproduction on the released Linux CLI

The [alpha.7 capture](../../../benchmarks/collection_growth/alpha7.json) preserves 36 workload and size combinations on one host. The executable digest, input digests, limits and raw samples accompany each run.
The [runner](../../../benchmarks/collection_growth/capture.py) checks the workload output. Three samples give the following medians.

| Native map entries | Elapsed seconds | Peak bytes reported by the program |
| ---: | ---: | ---: |
| 1000 | 0.379 | 78753792 |
| 2000 | 2.831 | 318689280 |
| 4000 | 21.020 | 1265971200 |

The VM map took 0.135, 0.518 and 2.102 seconds. Its internal peak is a logical charge, unlike the native resident peak.
Use the separate process RSS readings for cross-engine comparisons and retain both metrics. A zero internal peak on a populated collection cannot establish zero storage.

Four rows failed under the capture limits. Native set construction reached F008 at all three sizes under the 2 GiB address-space cap.
The VM needed 5.403 and 42.386 seconds at 1000 and 2000 elements. It timed out at 4000 after 60 seconds.
These failures belong to the baseline. A candidate must finish every row and pass both doubling checks.

## December 23 research decisions

The supplied lab establishes useful candidates. [Matched results](orders-lab.md) set the local baseline.
This is a screening of primary abstracts, papers and implementation articles. A design that relies on a paper
needs its complete algorithm and assumptions checked before implementation. No priority or novelty claim follows from this search.

### Value storage

- R20 and R28 use the ownership question from [Perceus](https://xnning.github.io/papers/perceus.pdf),
  [FP²](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/05/fip-tr-v2.pdf) and
  [mutable value semantics](https://arxiv.org/abs/2106.12678). A last syntactic use alone cannot exclude a borrowed key,
  escaped callback or a worker. Keep the original alive until evaluation can commit the replacement.
- R24 will compare geometric blocks to flat exact-capacity storage. The lab uses fixed 4096-row blocks.
  Its measurements cannot decide the geometric growth policy. Start at 64 elements, check additions, shifts
  and byte counts before allocation, and hoist block navigation out of scan loops. Measure spare capacity
  separately from touched pages, live bytes and reserved address space. [Optimal resizable arrays](https://arxiv.org/abs/2211.11009)
  studies different time and space tradeoffs. There is no optimality claim for this simple block scheme.
- R17 and R22 may specialize a declared and enforced range. A byte for `u8`, two for `int(0, 65535)` and
  four for `int(0, 1000000)` are storage choices. Check the original arithmetic, then validate, then store.
  Derive signed extremes without overflowing. Keep unknown shapes generic and convert JSON only after validation.
  Compare [range analysis](https://janders.eecg.utoronto.ca/pdfs/marcelaspdac13.pdf),
  [alternative layouts for algebraic types](https://arxiv.org/abs/2611.19113) and
  [FastLanes](https://ir.cwi.nl/pub/33289/33289.pdf) before extending compact scalar columns to packed layouts.
- R23 will measure the enclosing PRPL tag and pointer layout before choosing the cutoff.
  [Umbra](https://www.cidrdb.org/cidr2020/papers/p29-neumann-cidr20.pdf) and
  [CedarDB's string representation](https://cedardb.com/blog/german_strings) motivate a short inline payload.
  A standalone string cell of 16 bytes leaves less room when it must carry the PRPL value tag too.
- R32 will compare dictionary encoding with direct columns, including high-cardinality fallbacks and construction.
  [The C-Store executor](https://db.csail.mit.edu/madden/html/theses/ferreira.pdf) provides context for querying encoded values.
  Use an explicit occupancy marker. The lab's empty-slot convention collides with empty text. Its 200-element hit table
  cannot serve every possible byte code. Keep one-byte codes for 200 names and always report the separate dictionary cost.

### Fact consumers and scheduling

A fact must identify the binding and the program point. Preserve evidence through joins only where all incoming paths support it.
Meet ownership and ranges conservatively. Invalidate last uses and proof dependencies after a rewrite.
A pure call can throw, allocate or diverge. The [cycle investigation](cycles.md) records why a recursive component
cannot justify its own termination. Reject unknown effects. Require independent parity from AST interpretation and each lowering.
The [Cranelift author's measurements](https://www.cfallin.org/blog/2026/04/09/aegraph/) support trying local reuse before a full e-graph.
An idempotence rule needs value, error and ordering equivalence for all supported inputs. Test Unicode context, the minimum
integer, stable sorting, comparison callbacks, aliasing and repeated allocations. Sample agreement alone authorizes no rewrite.

R34 starts with a bounded nonnegative sum and a scalar tail. R35 requires a private result or complete precheck.
[Idempotent code generation](https://research.cs.wisc.edu/vertical/papers/2013/cgo13-idem.pdf) and
[vector overflow checking](https://cedardb.com/blog/vectorized_overflows/) concern different obligations.
A vector flag can identify a failing block. Replay must recover the first failing lane from unchanged inputs.
For example, adding one then subtracting one at the maximum integer has a representable final sum and a failing prefix.
Reject a reduction that proves only the final value. Exclude IO, Board, ordering dependencies and unbounded callbacks.
Charge replay scratch before selecting a path. Avoid generating two bodies for cold loops.

R33 starts with fully known lifetimes. Compare against [te-comp](https://arxiv.org/abs/2611.03710) and
[vMCU](https://arxiv.org/abs/2406.06542), both microcontroller inference designs.
A fixed tensor graph has stronger guarantees than arbitrary PRPL calls. A mandatory minimum over budget supports a
compile diagnostic. A conservative upper bound alone cannot prove failure. Preserve a catchable failure at its original site.

R10 first requires a literal common to every match of each branch. An empty or optional branch can invalidate that shortcut.
Compare a bit-parallel fallback and retain the current matcher for unsupported constructs. [RE#](https://arxiv.org/abs/2407.20479)
is a derivative-based reference. Its performance does not establish a bound for PRPL's fallback.

### Embedded stack and exclusions

R36 requires a working shared stack in alpha.8. [RTIC](https://rtic.rs/2/book/en/) places tasks on a shared stack under its scheduling model.
The cited [RTOS comparison](https://doi.org/10.1049/cdt2/7881841) was unavailable for full review.
The compiler needs a per-target bound on each callable frame, saved context, interrupt nesting and maximum
permitted preemption chain. Suspended tasks need independent continuation storage. Two same-priority run-to-completion
tasks use the maximum frame chain at that priority, while a preempting higher priority adds its chain.
Reject a fixed-size claim for unbounded recursion, unknown external stack usage, dynamic stack allocation or unbounded nesting.
The acceptance case must compare the reported byte bound with the linker map and compiler frame records on a
multi-task image, exercise worst-case interrupt ordering, check stack high-water marks and reject an undersized reservation.
Emulation can test behavior. Actual board results require separate access.

Do not introduce a full e-graph, similar function merging, binary loop rerolling or an FPGA backend for alpha.8.
[Sequence alignment](https://zwang4.github.io/publications/cgo19.pdf) would require a separate compiler transformation.
The supplied rerolling estimates were not independently verified. [Calyx](https://arxiv.org/abs/2102.09713) is a possible
future hardware project. Check 1.84 still requires paired local evidence for the existing toolchain choices.

## R21 collection growth on the Trust candidate

On 23 December 2026 the release-profile CLI with SHA-256
`25777817a25036525ab7f84a74e57d97e3248cb2036fc8e9022d24b640c5cef9` passed
`python3 -B benchmarks/collection_growth/verify.py <cli>` on x86-64 Linux.
It is an alpha.8 development build that still prints the alpha.7 version.
The [measurements](../../../benchmarks/collection_growth/alpha8-trust.json)
have SHA-256 `356e4b82a336373e374d34f084332ee08cefc4e6d7201522cd898784fbca730f`.
Re-run the command for each candidate. The snapshot documents this change only.

Each row lists the measured VM collection capacity or native peak slot bytes
at 1,000, 2,000 and 4,000 items. The last column gives the largest ratio over
both doublings across all five checked memory measures. Values are rounded.

| Workload | VM bytes | C11 bytes | Largest ratio |
| --- | --- | --- | --- |
| Integers | 81,920 / 163,840 / 327,680 | 24,784 / 49,360 / 98,560 | 2.00 |
| Floats | 81,920 / 163,840 / 327,680 | 24,784 / 49,360 / 98,560 | 2.00 |
| Records | 404,920 / 809,840 / 1,619,680 | 225,264 / 450,416 / 900,720 | 2.00 |
| Texts | 89,920 / 179,840 / 359,680 | 113,264 / 226,416 / 452,720 | 2.04 |
| Maps | 190,258 / 381,626 / 764,362 | 170,192 / 340,352 / 590,464 | 2.04 |
| Sets | 139,264 / 278,528 / 557,056 | 65,792 / 131,328 / 262,400 | 2.00 |

The 36 cases each check the size and every stored item in three timed runs,
then use a separate profile for engine identity, charge and storage. The checks
compare the median external peak RSS, median `mem.peak()`, profile RSS, charge
and storage. The receipt also records elapsed time and RSS after construction.
RSS includes process overhead. VM capacities exclude allocator metadata. Native
slots are 16-byte units. These figures do not establish equal `mem.limit` behavior
or the scale targets in R9, R17, R20, R22, R23 and R24.

Set insertion now retains the original item order with a membership index, verifies
equality on a hash hit and detaches shared inputs. Both engines finish all three
set sizes within the same 2 GiB and 60 second limits used on alpha.7. The median
4,000-item set runs took 11.156 ms in the VM and 3.819 ms in C11. The native
4,000-key map took 5.283 ms. Timings include process startup and checking every
item. The debug and release runs first caught a 2.991× jump in the native list
charge. Reusing the old arena tail for bookkeeping during growth reduced the
2,000 to 4,000 item change from 49,376 → 147,680 to 49,360 → 98,560 bytes.
Interleaved allocations and full-scale block growth remain separate R24 work.

## December 23 measurements after the private gate changes

The local release-profile CLI had SHA-256
`d1f5d568ef37e8a9f1e26286e67838e543f9cfa702c078c651ce9ad5dcee1bb0`.
The AMD Ryzen 7 PRO 8840HS Linux host used GCC 13.3.0 and CPUs 4 and 5.
Other tests ran concurrently. Treat these numbers as progress measurements.
The later gates still require isolated runs, comparisons with optimizations
disabled, and the complete collection and alias tests.

`benchmarks/collection_growth/capture.py` ran with `--scale --repeats 5`.
Each fresh process built the collection and checked its contents.
The table reports median elapsed time and the highest process RSS in decimal MB.
The PRPL column reports median `mem.peak` in decimal MB.

| Workload | Engine | Items | ms | PRPL MB | RSS MB |
| --- | --- | ---: | ---: | ---: | ---: |
| Map | C11 | 200,000 | 79.98 | 26.54 | 28.57 |
| Board | C11 | 200,000 | 231.77 | 94.41 | 94.24 |
| Integer push | VM | 100,000 | 90.33 | 0.80 | 48.54 |
| Integer push | C11 | 5,000,000 | 184.04 | 120.21 | 201.33 |
| Float push | C11 | 5,000,000 | 230.00 | 120.20 | 201.33 |
| `u8` push | C11 | 5,000,000 | 172.55 | 120.20 | 201.33 |
| `int(0, 255)` push | C11 | 5,000,000 | 181.66 | 120.20 | 201.33 |
| Three integers | C11 | 1,000,000 | 214.92 | 225.59 | 225.44 |
| Three `u8` fields | C11 | 1,000,000 | 237.27 | 225.58 | 225.44 |
| Short text | C11 | 1,000,000 | 155.66 | 117.35 | 117.18 |

Local inputs and raw samples are in `target/review.TsZHX7m9` under
`scale6.json`, `memory6.py`, `memory6/` and `memory6.json`. The bounded
cases stored the low eight bits of each index. The three fields used
consecutive indices. Their process peaks show no storage reduction yet.
The integer list's native charge reached 201,326,848 bytes. The difference
from `mem.peak` matters for R9.

The VM hit its step limit during the original map verification loop
(`status-memory6.log`). `memory6/map-flat.prpl` instead counted successful
comparisons for every key and checked the total, using the same step limit.
`map-flat6.json` recorded 284.95 ms and 62.96 MB in the VM, 99.56 ms and
42.21 MB in C11. The native map and VM push reached their headline targets
locally. The VM map exceeded 50 MB. R20 and R11 still need their full gates.

`benchmarks/orders_lab/capture.py --optimize` checked the matched inputs
against the independent expected totals. `orders-build6.json` and
`status-orders6.log` record the 1,000,000-row query at 56.433711 ms in PRPL
and 0.301504 ms in the sixth C variant, about 187× slower. The selective
query matched 1,250 rows in 55.090065 ms versus 0.211502 ms. R34 remains open.
