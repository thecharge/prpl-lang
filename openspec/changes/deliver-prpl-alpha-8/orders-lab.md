# Orders lab, 23 December 2026

## What the original experiment establishes

I ran the five supplied files in an isolated copy using the verified Linux alpha.7 executable.
The [original transcript](../../../benchmarks/orders_lab/original.txt) records both queries at one million rows.
All six C implementations returned the same sums. Neither matched PRPL.

| Query | Original C | Original PRPL | Matched oracle count |
| --- | ---: | ---: | ---: |
| Status 2 and uppercased country BG7 | 30,145,747,656 | 8,721,299,902 | 1,250 |
| All orders | 25,263,567,834,937 | 25,249,987,446,509 | 1,000,000 |

The C generator mixes bits of the index. The PRPL generators use modular arithmetic.
The shell script passes the row-count argument only to C. Its C timer selects the fastest of seven queries on one build.
The PRPL wall clock includes constructing a million records. Dividing those times would misstate the gap.

## Controlled comparison

[The adapter](../../../benchmarks/orders_lab/instrument.py) checks all five SHA-256 digests, copies the PRPL formulas into
the C generator, moves the construction clock ahead of the C dictionary setup and runs one query per process.
The [runner](../../../benchmarks/orders_lab/capture.py) checks the original PRPL executable first.
It wraps the build call and query statement in emitted C with monotonic timers. It aborts on a missing or ambiguous match.
An independent integer calculation supplies the count and sums. A stage must return the correct sum every time.
Counting is done in the oracle outside timing. The original programs only print sums.

Seven fresh processes per stage and query rotate stage order and alternate query order.
Both sides use GCC 13.3.0 at `-O2 -mavx2` with section garbage collection on a Ryzen 7 PRO 8840HS,
Linux x86-64, CPU affinity 4 and 5. RSS is measured by GNU time per process.
The table reports median milliseconds and decimal MB from [the alpha.7 run](../../../benchmarks/orders_lab/alpha7.json).
Construction includes precomputing the C name dictionary. PRPL still formats its text per row.
The C implementation assumes exactly 200 generated names and a fixed schema. Its case conversion is restricted to ASCII.

| Stage | Build for full sum, ms | Filter, ms | Full sum, ms | Filter peak MB | Full peak MB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Tagged C | 64.887 | 8.904 | 17.290 | 161.858 | 161.858 |
| Typed rows | 17.826 | 4.104 | 1.828 | 41.927 | 41.927 |
| Compact columns | 11.884 | 4.051 | 1.732 | 23.839 | 23.839 |
| Dictionary | 9.539 | 3.722 | 1.710 | 8.897 | 8.897 |
| Reuse uppercase | 9.603 | 1.049 | 1.722 | 8.897 | 8.897 |
| AVX2 | 9.370 | 0.151 | 0.206 | 8.897 | 8.897 |
| PRPL alpha.7 | 192.839 | 39.572 | 40.266 | 299.614 | 282.382 |

[The local development run before layout changes](../../../benchmarks/orders_lab/before-layouts.json)
used `--optimize`. Its median full sum took 45.152 ms against 0.264 ms for its paired stage 6.
All 196 timed sums across both receipts matched. The `--qualify` gate correctly failed at 170.93 times the paired full sum.
These are baselines. Changes in working set, machine, generated code or number of rows require paired remeasurement.

## Checked addition

With the original workload the 4,096-element loop took 207 ms scalar and 79 ms speculative across its repetitions.
At four million elements the times were 318 and 265 ms. The planted errors were found at 2049 and 2000001 respectively.
[Additional controls](../../../benchmarks/orders_lab/restart.c) tested both signs of overflow, adjacent failures, first and last lanes,
block boundaries, tails and successful results. The 144 checks passed with GCC and repeated under AddressSanitizer and UndefinedBehaviorSanitizer.
The harness supplies private scratch and copies only a successful result to visible storage. The prototype itself can write past
the failing item within a block. This observation rules out blindly reusing an aliased input for replay.
The experiment does not establish a safe reduction, a portable speedup, or PRPL error and line parity.

## Replay

Set `LAB` to the directory containing the five unmodified files. The captures require Linux x86-64 with AVX2.
Use an available CPU pair, identical for both runs. The runner never executes the supplied shell script.
The pinned source digests, options, generated-source digests and raw samples accompany each receipt.

```sh
cd benchmarks/orders_lab
python3 -B verify.py alpha7.json before-layouts.json
python3 -B replay.py "$LAB"
taskset -c 4,5 python3 -B capture.py "$LAB" "$RELEASED_CLI" previous.json --baseline
taskset -c 4,5 python3 -B capture.py "$LAB" "$CANDIDATE_CLI" current.json --optimize
python3 -B verify.py --qualify current.json
```
