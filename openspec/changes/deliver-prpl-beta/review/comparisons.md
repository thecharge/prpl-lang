# What PRPL costs in real use

[Decision](beta-readiness.md) · [Exact sources](fixtures.md) · [Raw timings](timings.csv) · [Data integrity](ingestion.md)

**Use the VM for short experiments. Measure the native build after an edit. Check the answer independently before shipping.**
Those three decisions produced different results on the same small program.

All times below are wall milliseconds unless marked otherwise. Brackets show the middle half of the samples.
The [method](fixtures.md#machine-and-measurement) covers affinity, validation, timing overhead, cache state and limitations.
The timing file contains 969 measured launches and 145 warm-ups. It includes a 31-run timing control.
No confidence claim extends beyond this Linux host. Repeated launches share kernels, files, thermal conditions and other users.

## From edit to executable

A developer changes the multiplier in one function. How long before a fresh executable contains the change?
I built the same source seven times after a warm-up. Then I built seven different revisions.
Each build used CPUs 12–15. I ran every resulting executable and checked its new value against Python.
The timer covers the build command alone. Each edited revision uses a previously unseen multiplier.

| Tool | Unchanged median [Q1–Q3] | Changed median [Q1–Q3] | Changed build median peak RSS in KiB |
| --- | ---: | ---: | ---: |
| PRPL alpha.1 with Zig 0.14.0 | 7.8 [7.5–8.9] | 706.0 [692.5–733.2] | 77,660 |
| GCC 13.3.0 | 84.6 [82.2–91.8] | 82.8 [81.5–89.4] | 27,116 |
| rustc 1.96.0 | 131.5 [128.8–133.8] | 128.3 [122.2–134.7] | 108,072 |
| Go 1.26.1 | 56.6 [53.8–59.1] | 185.2 [179.8–202.5] | 63,104 |
| Zig 0.14.0 | 435.0 [421.5–457.0] | 419.8 [413.8–433.6] | 99,456 |

The changed PRPL build took about 90 times the unchanged median. This is the main cost hidden by a warm-build headline.
The [cache key](../../../../crates/prpl-backend-c11/src/cas_cache.rs#L17) includes generated C.
An edit that changes that translation unit changes the key. It also includes the compiler setting and optimization flags.
I did not instrument per-stage cache hits. The timing gap alone cannot identify how much time Zig spends linking.

These are direct compiler commands. Go uses its [build cache](https://pkg.go.dev/cmd/go#hdr-Build_and_test_caching).
Rust used standalone rustc. [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html#incremental) expose different incremental behavior.
Zig used ReleaseFast. C and Rust used optimized flags. The executable formats and checks differ.
The results cannot predict full workspace builds, static parity, or a specific IDE workflow.

**Alpha action.** Replace the [comparison guide’s single warm figure](../../../../docs/guides/language-comparison.md) with two measured columns.
Profile frontend, generated C, runtime compilation and linking separately before changing cache design.
Repeat with a comment edit, a private body edit, a public signature edit and a stale dependency.
The new value check belongs in the performance test. Reusing an old binary would make the fastest result invalid.

## Compute

Each process takes runtime input. A recursive function evaluates Fibonacci. A second loop updates a dependent integer state.
The loop counts states divisible by seven and returns that count plus the final state.
These test function calls, branching and integer arithmetic. They say little about vector throughput or bulk allocation.
The programs implement the same recurrence without memoization. Compilers remain free to transform it.
All intermediate integer products fit exactly within JavaScript’s safe integer range.

I used CPU 10, three warm-ups and 21 measured launches per populated cell.
The timing control launched `/usr/bin/true` at 1.671 ms median. Read the shortest cases as startup measurements.
I did not subtract that control. Each measured answer matched the Python output byte for byte.

| Runtime | Fib 25 | Fib 32 | 200,000 steps | 10 million steps |
| --- | ---: | ---: | ---: | ---: |
| Expected output | 75025 | 2178309 | 868177343 | 894580368 |
| Native PRPL | 8.337 | 179.191 | 10.527 | 463.502 |
| PRPL VM through CLI | 1533.944 | — | 87.662 | — |
| GCC | 2.511 | 5.775 | 2.976 | 46.244 |
| Rust | 2.934 | 9.182 | 3.326 | 40.908 |
| Go | 4.038 | 15.065 | 4.250 | 48.002 |
| Zig | 2.044 | 7.630 | 2.412 | 38.467 |
| CPython 3.12.3 | 31.686 | — | 39.931 | — |
| Node 24.14.1 | 46.182 | 63.451 | 49.458 | 421.630 |

Dashes mark unmeasured cells. A separate VM run at Fib 28 exited 2 with F006, the execution step limit.
I reserved the longer cases for native and JIT peers. CPython also supplied their untimed expected output.

For ten million steps PRPL used 462.9 ms median CPU time. Its wall interquartile range was 445.6–470.2 ms.
GCC used 45.8 ms CPU and 45.3–50.5 ms wall between quartiles. Startup cannot explain the difference.
The [value emitter](../../../../crates/prpl-backend-c11/src/emit_val/expr.rs#L333) routes arithmetic through runtime helpers.
Inspect generated assembly and profiles for this fixture before attributing the difference to dispatch, checks or call overhead.
Keep arithmetic failure semantics fixed in any optimization comparison.

The native executable occupied 65,888 bytes. That is attractive for a self-contained tool.
I would avoid a binary-size ranking across these flags. Dynamic linkage, symbols and runtime availability differ.

## Search

The [seeded file](fixtures.md#input-and-aggregation) has 100,000 rows, shuffled field order and variable payload lengths.
I used CPU 4, two warm-ups and eleven measured file launches per case.
Each command counted lines. I compared stdout against GNU grep 3.11 and required success.
The tests establish equal counts. A line-by-line digest remains stronger evidence of identical matching.

| Pattern | Count | prpl-grep | rg 14.1 | rg without mmap | GNU grep |
| --- | ---: | ---: | ---: | ---: | ---: |
| `"seq":81379,` | 1 | 28.341 | 12.420 | 15.506 | 17.853 |
| `checkout` | 33,461 | 15.915 | 13.575 | 14.733 | 18.113 |
| `"level"` | 100,000 | 28.499 | 20.279 | 20.376 | 20.635 |
| `latency_ms":[5-6][0-9][0-9]` | 19,792 | 318.033 | 16.909 | 18.970 | 35.447 |

The literal patterns differ in length and frequency. This comparison cannot isolate match density alone.
The regex gap persists when rg reads without mmap. Investigate matching cost before focusing on file mapping.
For regex the median peak RSS was 780 KiB for PRPL and 29,996 KiB for default rg.
Disabling mmap reduced rg to 6,376 KiB. File-backed resident pages and private memory have different costs.
Show both modes on the site and report throughput together with memory.

## Worker limits and memory

The [work fixture](fixtures.md#execution-and-memory) contains 64 independent jobs with 50,000 modular updates each.
An independent modular exponentiation check gave 67,775,112,218. Every measured run returned it.
I allowed CPUs 0, 2, 4, 6, 8, 10, 12 and 14, one thread from each sibling pair.
Each setting received two warm-ups and 15 measured runs.

| cap | Wall median [Q1–Q3] | Median CPU ms |
| --- | ---: | ---: |
| 1 | 96.9 [93.6–100.3] | 95.2 |
| 2 | 93.7 [91.2–104.8] | 92.9 |
| 4 | 94.0 [91.5–97.5] | 92.5 |
| 8 | 94.5 [91.6–107.7] | 92.4 |

One separate `strace -f -e trace=clone,clone3,fork,vfork` run per executable showed no worker creation.
The [native range loop](../../../../crates/prpl-backend-c11/src/emit_val/stmt.rs#L475) emits nested loops.
CPU time tracks one core. This path showed no parallel execution.
Other operators, configured schedulers and waiting jobs need their own tests.
[Chapter 8](../../../../docs/language/08-cap-concurrency.md) should qualify the claim until it shows overlapping work.

I also collected a range under `mem.limit(1<MB>)`, returning its length or −1 on failure.
These single observations use GNU time around the native binary or the whole VM command.

| Elements | Native result | Native peak KiB | VM result | VM peak KiB |
| --- | ---: | ---: | ---: | ---: |
| 10,000 | 10,000 | 1,024 | 10,000 | 29,316 |
| 30,000 | 30,000 | 2,304 | 30,000 | 33,388 |
| 60,000 | 60,000 | 4,480 | 60,000 | 37,888 |
| 100,000 | 100,000 | 8,448 | 100,000 | 44,704 |
| 500,000 | −1 | 24,576 | F006 | 113,296 |

The [native emitter](../../../../crates/prpl-backend-c11/src/emit_val/expr.rs#L185) charges the list after building it.
The [size estimate](../../../../crates/prpl-backend-c11/c_src/rt_ops.c#L676) charges 16 plus eight bytes per element.
That gives 800,016 for the successful 100,000 case. The list grows before the accounting check.
RSS also includes other allocations. These observations cannot establish an exact allocation overrun in bytes.

Define whether the contract covers logical retained data, allocated arena space or process memory.
Charge growth before allocation if the goal is a hard allocation bound.
Add a peak counter inside the boundary and verify cleanup after each failure.
Publish [container limits](ingestion.md#one-gib-under-equal-limits) separately from language accounting.
