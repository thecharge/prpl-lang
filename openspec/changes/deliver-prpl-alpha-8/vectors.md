# Vector storage and execution

These checks cover sections 34.17 and 34.27–31 after the HTTP, memory and SIMD changes.
Use the [benchmark commands](../../../benchmarks/vector_db/README.md) with a fresh target directory.
The initial compiler had SHA-256 `5c0dbfec85f2a5f6388db0d9fd61974923e73dcce9757c3d48118f8f6614c7f4`.
Its optimized Linux server had SHA-256 `4ae57666781b77b54e9c25a9e6301058224c4868ad9ee87a850376fe7be3be13`.
The original generated C digest was `be56ff502e11d6fea0ed961c79bdec8f7484d4b6b25afc26e88b92709ce15ba3`.
Local results live under `target/stations-install.0cVfuZrO/vector`.

## Recovery and visibility

Set `server` to the optimized executable path and `bench=benchmarks/vector_db`.
Run `node "$bench/chaos.mjs" "$server"` and `node "$bench/backup_drill.mjs" "$server"`.
Repeat both using `"$PRPL_BIN" run --vm examples/vector_db/server/mini_qdrant_server.prpl --` in place of the executable.
The inputs come from deterministic generators in the two tests.

| Test input | SHA-256 |
| --- | --- |
| [Crash drill](../../../benchmarks/vector_db/chaos.mjs) | `2b3e983cbdd2018c121dc74ede5a15a6ffd4357a2f952e57b2a56df1ddc59759` |
| [Backup drill](../../../benchmarks/vector_db/backup_drill.mjs) | `e3a6277818d38c60272992b8f043bd8775a1ebd9678e6185b65018bda02c189c` |
| [Partition test](../../../benchmarks/vector_db/partition_probe.c) | `38ff847bb90c349e4113214e41646fe8e9574e484e4809be4e9e139e780993bc` |
| [Concurrent reader test](../../../benchmarks/vector_db/concurrency.mjs) | `63e9c5840c42808391bf71aebc89ef8617049a6e1c1a6950d8e4e9e2b45cf46e` |

Both engines recovered exactly 511 surviving rows after 512 acknowledged inserts and one deletion.
The unfinished upload received no reply before process termination.
Each ID, vector, group and verification flag matched. Every exact search returned the independently ranked ten IDs.
Both restored all 10,000 rows, reversed 1,000 deletions and 500 replacements, and removed 500 new rows.
Flipping one byte produced HTTP 400. Every row and the integer index survived.
Both recovered 10,001 points in two collections from a cold start.
Run `node "$bench/snapshot_crash.mjs" "$server"` for the native publication test.
All 18 fsync, five linkat and five rename interruptions allowed verified downloads and a new backup on restart.

Run `node "$bench/concurrency.mjs" "$server"` for 32 concurrent uploads, 64 paired reads and searches, and 1,025 indexed points.
The original [fence probe](../../../benchmarks/vector_db/fence_probe.h) omitted the reader's handler argument. It now matches the generated request path.
Compile the partition test with generated `test_server.c` on the include path.
Use GCC with `-std=c11 -O1 -g -no-pie -fsanitize=address,undefined -fno-sanitize-recover=all -lm -pthread`.
Repeat with Zig cc and `-std=c11 -O1 -g -UNDEBUG -fsanitize=thread -lm -pthread`.
The sanitizer symbols were present. Both runs completed under the 20-second timeout.
Segment one staged 256 writes while segment zero waited. Readers saw the old epoch throughout staging.
A forced allocation failure discarded both patches. Retry published both epochs and all 256 writes.

## Timing

The [span reader](../../../benchmarks/vector_db/stage_times.py) previously rejected valid per-request traces.
The prefix driver now identifies each server run and checks complete request groups within its program interval.
The [negative tests](../../../benchmarks/vector_db/test_stage_times.py) reject swapped nodes, parents, mixed requests and missing stages.
The [input manifest](../../../scripts/vector_qualification.py) verified the 100K vectors and queries.
Run the 10K prefix command in the benchmark guide. The trace digest was `002716d5b99025a1c015f634a16e215c96e67f15247dcdd25861f1c9c82e9e92`.
The [nine measurements](../../../benchmarks/vector_db/results/lab/alpha8-prefix.txt) cover ten uploads, 152 segment jobs and 5,000 queries.
Total import took 2.159 seconds and active indexing took 1.785 seconds.
Planning and publication overlapped for 0.845 seconds.
Recall reached 99.868% at 880.052 requests per second. Indexing exceeded the 1.5-second limit.
The earlier rejected trace also missed the indexing target at 2.047 seconds.

## VM upload memory

Run `node benchmarks/vector_db/index_memory.mjs "$PRPL_BIN" run --vm examples/vector_db/server/mini_qdrant_server.prpl --`.
The generator digest was `9b073c21296ed2a8db48fdca5c71b4680bd8f8bd38adab7296f3ead6faee6cf5`.
The first upload peaked at 46,296 KiB against a strict limit below 46,080 KiB.
Moving function bodies instead of copying them reduced memory but upload six still reached 46,080 KiB.
Moving closure captures out of scalar slots brought the peak down to 44,268 KiB over ten uploads.
The first retained sample was 43,708 KiB. No request changed its step allowance.
Each payload occupied 26,744,777 bytes. All ten checks verified the row count, index count and three complete returned vectors.
The VM build digest was `a4d55322375bcc66e18922d4b1c16c672c7efad464248c7bf5bc482187a9c590`.
Peaks in KiB were 43708, 43908, 44028, 44148, 44268, 44268, 44268, 44268, 44268 and 44268.
Retained memory matched each peak at the end of its request.
The [delivery script](../../../benchmarks/vector_db/verify.sh) now runs both upload memory checks again.

## Matched host and charts

Section 34.20 repeated the comparison directly after the prefix miss. This is diagnostic evidence only.
Run `node benchmarks/vector_db/compare.mjs "$server" target/delivery/vector-runner 100K "$out"` in an empty output directory.
The [development snapshot](../../../benchmarks/vector_db/results/dbpedia-100k/alpha8) contains ten runner observations, two summaries and nine stage timings.
It used the original optimized server above. Both engines used the same host, runner, input, and settings.
The upstream runner matched all 78 sources at SHA-256 `1986fa4175a5a569091eac5c3f3739869888015f3060e759425164463dd88a84`.
The input verifier matched both [dataset digests](../../../scripts/vector_qualification.py).
The PRPL span file digest was `ed47829cad7762cb5345848bf2c6ae3b39a21155c0b5b9eaffbeb08f988bd52f`.
Each search row covered 5,000 queries using oversampling four, rescoring, M 64 and construction width 512.

| Engine | Upload s | Total s | Peak KiB | Width | Recall at ten | Serial requests/s | 100 clients requests/s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| PRPL | 16.362 | 56.377 | 1,638,676 | 64 | 99.204% | 342.100 | 1,415.038 |
| Qdrant 1.16.0 | 16.553 | 41.605 | 2,802,008 | 64 | 99.700% | 343.356 | 1,195.431 |
| PRPL | 16.362 | 56.377 | 1,638,676 | 128 | 99.738% | 269.754 | 632.074 |
| Qdrant 1.16.0 | 16.553 | 41.605 | 2,802,008 | 128 | 99.932% | 297.893 | 779.901 |

Section 34.21 remains open. PRPL missed both upload limits, the total limit, serial throughput and recall at width 64.
The width 64 concurrent rate and peak memory passed. The wider search cannot replace the width 64 result.
The [JavaScript gate](../../../benchmarks/vector_db/qualification.mjs) rejected all four categories on replay.
The [Python reader](../../../scripts/vector_evidence.py) validates each summary against raw reports and pins all thirteen files together.
Run `python3 -B tests/hooks/test_vector_qualification.py`. Fourteen checks passed, including missing files, replacement, coordinated peak changes and restoration.
For 34.22, `node web/test_vector_db.mjs` checked 30 accessible values, captions and text against both downloaded summaries.
The tables remained reachable at 320, 390, 768 and 1280 pixels. The earlier charts retain their original inputs.

## Packed batches and exhaustive rankings

The original native upload peaked at 46,344 KiB on request one and failed.
Directly calling the array operation from the parallel loop triggered ordered execution. The worker check rejected that experiment.
The compiler now permits read-only quantization inside an independently checked function.
The [worker check](../../../benchmarks/vector_db/check_workers.py) verified all six submissions and the packed operation.
The compiler regression also checks that a printing wrapper stays ordered.
The packed build used compiler `b1a0660e06168172a7f8633fb110ca5ed7f564499d2fe3676353a2baaa02b173`.
The server digest was `1f5ac122672168be4a9a14e879c11b06da24f0bcb175744d99fe9c75ceb5d2fa`.
Native peaks in KiB were 42796, 34268, 34408, 34452, 34452, 34336, 34224, 34228, 34248 and 34244.
Retained memory moved from 20,900 to 20,984 KiB.

For 34.18 run the [score check](../../../benchmarks/vector_db/score_gate.py) before timing, using the benchmark guide.
It checks malformed rankings and recovery, then sorts all 10,000 scores for 128 equally spaced queries.
The [exact results](../../../benchmarks/vector_db/results/lab/alpha8-scores.txt) matched all 1,280 IDs in order. Packed traversal recovered 1,276.
Maximum absolute error against scalar summation was 5.054 × 10⁻⁹ or less for both paths.
Six SIMD checks passed, including all prefix lengths through 768 and unaligned binary32 and binary64 inputs.
The [second prefix](../../../benchmarks/vector_db/results/lab/alpha8-packed.txt) reduced inclusive quantization time from 607.1 to 65.7 ms.
Active indexing still took 1.651 seconds. The trace digest was `00eae79263097ad9d377928baf991108fa09063df6a0185153f487fba3bf1b3f`.

The [gateway regression](../../../benchmarks/vector_db/verify.sh) passed again after the drain changes.
Compiler `e4832d042a683dd7cbc547bc4258cd078006a45c9881745603020ec80d005314` ran both typed uploads of 26,740,759 bytes.
Peak resident sizes were 31,876 and 10,008 KiB. Both paths rejected bad inputs and recovered.
The run covered nested limits, single-byte windows, concurrent uploads, pipelined requests and connection closure.
The earlier VM timeout under load remains recorded separately from these correctness results.
The 100K performance gates remain open.
