# DBpedia qualification on December 17

Production remains blocked. The application source was a41a640.
The launcher at f3d1397 needed the host PID correction in compare.mjs before recording results.
The optimized server SHA-256 was a93ba0101d0a518bf29b25fb2fa55fe839fe9cd11d28aa2c220b86c0f50a13a1.
The Linux host had 16 logical CPUs and 39 GiB available. Both servers ran on this host.
We verified the 100,000 by 1,536 matrix and both extracted files. The archive SHA-256 was 2132e103720e417f84e98ab8cc01803be64df1e95a64102eb541ab39de8a9e6d.

```sh
node benchmarks/vector_db/compare.mjs target/gauntlet/scale-native target/delivery/vector-runner 100K target/gauntlet/dbpedia-100k-02
node benchmarks/vector_db/soak.mjs target/gauntlet/scale-native
```

Qdrant completed all four runs. See [the raw reports](../../../../benchmarks/vector_db/results/dbpedia-100k/).
PRPL timed out during upload. We terminated this attempt after the 180-second sample.
No PRPL recall or throughput exists for this comparison. The runner queue count cannot establish accepted writes.
The filtered and 1M comparisons remain blocked. No qualification receipt was issued.
The independent mixed-load check ran 50,000 queries in 26 seconds with 109 upserts.
Live RSS rose from 14,604 KiB after warmup to 14,688 KiB. The longer test below supersedes this short diagnostic.

## Isolate insertion costs

We sent the first 1,024 DBpedia points in two sequential requests. Each request carried 512 records.
The collection used cosine, M 64, construction width 512 and the same scalar settings.
We checked the collection count after each response. These measurements include client serialization.

| Point IDs | Previous seconds | Packed reduction seconds |
| --- | ---: | ---: |
| 0 through 511 | 16.8216 | 4.7498 |
| 512 through 1023 | 32.6064 | 12.7717 |

The compiler now checks both storage layouts, lengths and every possible integer prefix before reducing packed products.
The regular loop handles uncertain inputs. ASan and UBSan covered short inputs, extreme accumulators and recovery.
The second request still takes over twelve seconds. This diagnostic cannot qualify concurrent ingestion.

The installer fixture used the debug CLI and the exact ZIP from the site.
The installed workspace matched the source tree. Its VM replay matched the published trace.
The release archive still needs qualification with its actual compiler.

## Follow-up with sparse Board transactions

The full-copy build failed the 902-second soak. Live RSS grew from 24,064 to 27,832 KiB.
The native runtime now logs changed keys and resolves untouched keys through the parent.
The first sparse build passed after 901 seconds. Its 10,000-query sample was 23,024 KiB.

```text
elapsed_s 901 queries 1080000 upserts 1511 payloads 1511 snapshots 15 VmRSS_KiB 22900
Mixed soak passed: 900 seconds, verified backups, payloads, upserts and searches.
```

The next optimized binary had SHA-256 `732bec81365a50b759faf5e479e6ff53ef644a5fadb8460a6ee521c8292e6f32`.
Four sequential DBpedia writes returned HTTP 200. Each carried 512 points with 1,536 dimensions.
The client checked the collection count after each request.

| First row | HTTP seconds | Server seconds |
| ---: | ---: | ---: |
| 0 | 3.7385 | 3.1049 |
| 512 | 7.9611 | 7.3738 |
| 1024 | 9.4332 | 8.8188 |
| 1536 | 10.8003 | 10.1766 |

These timings exclude concurrent upload workers. They cannot establish production throughput.
The server still constructs graph links under the write lock before replying to `wait=false`.
The upstream timeout remains 30 seconds. Keep 16 upload workers and measure both import and indexing time.
The release validator now reconstructs each winner from the upstream upload and four search reports per engine.
It rejects altered measurements, missing executable digests and slower qualifying rows.

## Sustained workload on the revised runtime

The [complete transcript](../../../../benchmarks/vector_db/results/soak.txt) supplies the figures on the benchmark page.

```text
elapsed_s 10 queries 10000 upserts 17 payloads 17 snapshots 1 VmRSS_KiB 21420
elapsed_s 900 queries 1285000 upserts 1114 payloads 1114 snapshots 15 VmRSS_KiB 22216
Mixed soak passed: 900 seconds, verified backups, payloads, upserts and searches.
```

The test passed. The wrapper rejected the changed CLI digest after Cargo rebuilt the executable.
The workspace CLI generated identical C. GCC reproduced the running executable byte for byte.
The C source SHA-256 was `64c469aa57fc4f2637ef9e411c1f6fe37acd2a7fbb897dd1de4c5508fd01514c`.
The server SHA-256 was `a1e0d897d741fefbd7eb58f9a54770812201d9bb388d704d2181d3626f8d54ac`.
This evidence does not qualify a clean release candidate.

## Same-host comparison after the Board changes

The [upstream files](../../../../benchmarks/vector_db/results/dbpedia-100k/sparse/) contain the Qdrant upload, search results and PRPL progress.
Qdrant uploaded 100,000 points in 16.898 seconds. Its peak RSS reached 2,780,768 KiB.
PRPL timed out during upload. We stopped the run after 180 seconds. Peak RSS reached 1,196,880 KiB.
PRPL has no search result for this comparison.

| Engine | Clients | ef | Queries/s | Recall@10 | Mean ms | P95 ms | P99 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Qdrant | 1 | 64 | 356.70 | 0.99720 | 2.79 | 3.32 | 3.81 |
| Qdrant | 1 | 128 | 298.65 | 0.99946 | 3.33 | 3.94 | 4.37 |
| Qdrant | 100 | 64 | 1161.13 | 0.99720 | 10.31 | 18.08 | 29.18 |
| Qdrant | 100 | 128 | 791.60 | 0.99946 | 90.41 | 125.29 | 153.02 |

Identical retries now preserve graph revisions. Replaying the first 512 rows took 0.706 seconds, down from 5.937 seconds.
The first write took 3.099 seconds. This single-client check does not qualify concurrent uploads.

## Background indexing review

The optimized executable SHA-256 is `3bf1659d46aa1b851d36cea648087a025e5c935d102e2d38a77f0a63ce2e9178`.
The original upstream runner sent all 100,000 points. The service reported 100,000 stored points and 757 indexed points.
The runner waits for a complete graph. These times measure upload only.

```text
Running experiment: qdrant-rest-sq8-m64-ef512 - dbpedia-openai-100K-1536-angular
Upload time: 13.96483214898035
Total import time: 38.98012747406028
Running experiment: prpl-rest-sq8-m64-ef512 - dbpedia-openai-100K-1536-angular
Upload time: 43.89536332082935
```

The smaller scaling gate waits for a complete graph before starting measurements.

```text
cores=1 parallel=16 RPS=3113.28 Recall@10=1.0
cores=1 parallel=100 RPS=3049.33 Recall@10=1.0
cores=4 parallel=16 RPS=5546.31 Recall@10=1.0
cores=4 parallel=100 RPS=4994.52 Recall@10=1.0
searches=1000 Recall@10=1.0 mmap+munmap=0
```

A Euclidean query first returned row 0 instead of row 511.
The candidate cutoff split a group with equal quantized scores. Reranking now includes every tie in the search beam.
The VM executes the maintenance callback between requests. Native workers release the writer lock between groups.

```text
Background indexing, query visibility, retry, replacement and deletion passed. 1023
SIGKILL during indexing. Restored all 512 points, payloads and vectors.
An invalid maintenance result stopped the listener.
```

The local build remains unqualified. Complete indexing, measure both recall targets, then run all three filtered workloads.
Measure free memory before the 1M run. Preserve the 25 GB cap.
Keep suite changes on local main. Do not commit any suite before its gate passes.

## Repeat soak with fixed executable digests

The repeat used the background indexing build before the explicit oversampling correction.
The compiler hash remained stable. The server and generated C matched both digest checks.
The [full transcript](../../../../benchmarks/vector_db/results/soak.txt) supplies the updated web measurements.

```text
elapsed_s 8 queries 10000 upserts 14 payloads 14 snapshots 1 VmRSS_KiB 23052
elapsed_s 901 queries 1015000 upserts 1604 payloads 1604 snapshots 15 VmRSS_KiB 23132
Mixed soak passed: 900 seconds, verified backups, payloads, upserts and searches.
target/gauntlet/maintenance-soak: OK
target/gauntlet/maintenance-soak.c: OK
target/debug/prpl: OK
```

The previous candidate passed 772 workspace tests. The vector gate then caught an explicit oversampling regression.
The corrected search respects caller limits while retaining tied candidates by default.
Native, VM and sanitized tests now cover both behaviors. The previous benchmark cannot qualify this change.

## Query packing and recovery follow-up

The server generated boxed query vectors. The packed multiplication guard therefore rejected a stored-code and query pair.
The compiler now narrows eligible, uniquely owned comprehension buffers after checking every value.
A local diagnostic used the first 512 DBpedia vectors and queries from rows 512 through 711.
Both runs used Cosine, M=64, ef_construct=512, ef=128, oversampling four and ten results.

```text
target/gauntlet/bounded 200 searches 7.328448964981362 bf7ee7d9f9e7366791c53bf56d405173cab0bf169edf621c3576dd9dc35a29a3
target/gauntlet/packed-query 200 searches 1.7359208310954273 bf7ee7d9f9e7366791c53bf56d405173cab0bf169edf621c3576dd9dc35a29a3
```

This small diagnostic cannot establish full-scale recall or throughput.
The next soak failed after its last successful sample.

```text
elapsed_s 331 queries 395000 upserts 464 payloads 464 snapshots 6 VmRSS_KiB 22080
[TypeError: fetch failed] {
  [cause]: SocketError: other side closed
```

The client reported UND_ERR_SOCKET. The native idle clock discarded fractional seconds.
A new test checks late reuse and subsequent expiry. Qualification requires a fresh complete soak.
The previous workspace run counted 774 passing tests. VM doctest compilation failed after a dependency changed during that run.
Rebuilding the VM doctests resolved the missing dependency. The whole candidate still requires verification.

## Background index failure and pressure test

The 100K run accepted every point. The last confirmed progress sample showed 73,501 indexed vectors.
The server then stopped. The memory sampler lost the exit status while reading the terminated process.
The comparison produced no PRPL search results. The cause of termination remains unconfirmed.
The runner now reports the child exit status, signal and fault identifier. It suppresses raw server logs.

The width-512 regression traverses 8,192 improving neighbors. It uses the normal five-dimensional Dot kernel.
The previous code exhausted its 64 MB scratch budget. The revised code ranks incoming neighbors before merging each group.
The ordered replay remained byte-identical. The pressure case passed under ASan and UBSan.

```text
candidate replacement exceeded the construction budget
Command exited with non-zero status 1
elapsed=0.06 maximum_kib=75612
8192 improving candidates ranked within 64 MB. Verified all 512 positions.
elapsed=0.04 maximum_kib=30844
```

The workspace passed 774 tests with compiler SHA-256 `0c796a43c01863f854b21af233668e656ddf1072ea70bd1df305769bdf78b632`.
The graph change still requires the separate real-scale comparison.

## Idle connection recovery

The native socket regression and mixed workload both passed after the deadline correction.
The GCC build used the corrected runtime before the neighborhood merge.
Retained RSS rose from 23,124 to 23,252 KiB after warmup. This run cannot qualify a different build.

```text
Reused the same socket after 4.5s, idle close after 5007 ms. Reconnected.
elapsed_s 900 queries 1620696 upserts 1362 payloads 1362 snapshots 15 VmRSS_KiB 23252
elapsed_s 902 queries 1625000 upserts 1365 payloads 1365 snapshots 15 VmRSS_KiB 23252
Mixed soak passed: 900 seconds, verified backups, payloads, upserts and searches.
```

## Invalid filter exclusions

A text value against the integer index selected all 48 rows through an invalid exclusion.
Unknown predicate and range options were silently ignored.
The shared predicate parser now rejects these requests before count, search, payload clearing or deletion.
The VM, optimized GCC and sanitized GCC runs each produced the following output.

```text
Invalid exclusions: 48 requests rejected. All points, vectors and payloads unchanged.
Indexed filters matched exhaustive rankings before and after updates. Threshold 100
Invalid exclusions: 48 requests rejected. All points, vectors and payloads unchanged.
Indexed filters matched exhaustive rankings before and after updates. Threshold 1
```

The official client repeated its lifecycle on a separate loopback port.
The 100K comparison starting at midnight uses the preceding binary.
Its results cannot qualify the corrected server.

## Optimized soak failure

The corrected filter build passed the crash drills. The same optimized binary exceeded the memory retention gate.
Warmup ended at 15,200 KiB. Final RSS reached 16,556 KiB, up 8.92%.

```text
elapsed_s 6 queries 10000 upserts 10 payloads 10 snapshots 1 VmRSS_KiB 15200
elapsed_s 902 queries 1485000 upserts 1461 payloads 1461 snapshots 15 VmRSS_KiB 16556
AssertionError [ERR_ASSERTION]: RSS grew over 5% after warmup
```

## Scratch page regression

The arena kept variable pages up to 128 KiB. Reuse required the next allocation to match that exact size.
The regression exercised 32 different allocation lengths above 64 KiB.
Retaining only standard pages broke the syscall gate. The revised allocator uses two size classes.
The 64 KiB and 128 KiB classes share the same 16-page limit. Larger buffers leave the arena on rewind.

```text
RuntimeError: Missing traffic or excessive mappings: 2000
Reused one medium page for 32 variable sizes. ASan verified both page classes.
cores=1 parallel=16 RPS=2454.97 Recall@10=1.0
cores=1 parallel=100 RPS=2562.35 Recall@10=1.0
cores=4 parallel=16 RPS=4569.15 Recall@10=1.0
cores=4 parallel=100 RPS=4632.52 Recall@10=1.0
searches=1000 Recall@10=1.0 mmap+munmap=0
Upload 1 VmRSS KiB { peak: 39988, retained: 14948 }
Upload 9 VmRSS KiB { peak: 40156, retained: 15172 }
Upload 10 VmRSS KiB { peak: 39844, retained: 15176 }
```

## Upstream 1M dataset identity

The runner names the dataset dbpedia-openai-1M-1536-angular.
The downloaded archive measured 5,098,686,329 bytes. Its MD5 matched the storage provider's object metadata.
The extracted vector array contains 975,000 rows. The reader checked 5,000 queries and the bounds of their ground truth IDs.
These are input checks only. They do not measure throughput or recall.

```text
(975000, 1536) float32 5000
ffa7fbc20d451266a26232fc250fcbbc154d3ba406845cbcc638ebdb837fa747 tests.jsonl
5605c09cc553e7fea38cbf025622ab48097edaf4a6f817d85f39579b67c579c9 vectors.npy
Verified both registry entries and the four SHA-256 digests.
```

## First completed 100K search comparison

The upstream runner finished both imports and all eight search configurations.
The [reports](../../../../benchmarks/vector_db/results/dbpedia-100k/beam/) include raw timings and every 30-second memory sample.
Each run used 5,000 queries. The PRPL executable had SHA-256 `7371cf82490177cf05a028aa15078402d2ab6a17ddeab27ca0013e7d88e55202`.
These runs predate the filter, scratch and graph corrections. The mixed soak overlapped part of indexing.
The two engines ran sequentially on this host. The comparison cannot qualify a release.

| Engine | Clients | Width | RPS | Mean ms | P95 ms | P99 ms | Recall@10 |
|---|---:|---:|---:|---:|---:|---:|---:|
| PRPL | 1 | 64 | 93.10 | 10.72 | 14.47 | 16.32 | 0.97296 |
| PRPL | 1 | 128 | 65.08 | 15.34 | 22.16 | 25.15 | 0.98384 |
| PRPL | 100 | 64 | 302.11 | 323.18 | 422.19 | 730.41 | 0.97296 |
| PRPL | 100 | 128 | 186.91 | 521.97 | 963.12 | 1822.87 | 0.98384 |
| Qdrant | 1 | 64 | 349.16 | 2.85 | 3.40 | 3.88 | 0.99722 |
| Qdrant | 1 | 128 | 296.71 | 3.36 | 3.98 | 4.35 | 0.99936 |
| Qdrant | 100 | 64 | 1186.68 | 9.85 | 15.93 | 21.17 | 0.99722 |
| Qdrant | 100 | 128 | 772.78 | 88.14 | 128.31 | 158.46 | 0.99936 |

```text
Upload time: 18.658272814936936
Total import time: 43.70018698298372
Upload time: 44.53238291898742
Total import time: 3064.3263325071894
AssertionError [ERR_ASSERTION]: prpl-rest-sq8-m64-ef512 missed recall 0.99 at parallel 1
```

A separate regression inserted 33 identical vectors followed by an orthogonal vector.
An exact query returned row 33. A full-width traversal returned row zero.
Base nodes now reserve a reciprocal link to an older node within the existing degree bound.
This fixes the isolated regression. The contribution to the measured recall gap remains unknown.

```text
5D outlier reachable through both HNSW routes after three replacements.
7D outlier reachable through both HNSW routes after three replacements.
5D and 7D collection, batch, query and projection tests passed.
```

The corrected server also preserves the graph when only payloads change.
The native and VM package tests check revision numbers and stored payloads.

## Optimized workload after the payload and graph fixes

The earlier optimized run supplied these measurements.
The executable SHA-256 was `4f924b65289e100f99cb116482761731a54eb0a3c769932d35150ee493deffed`.
Memory rose 2.92% from 15,492 KiB at 10,000 queries.
This build predates the indexed upload fix.

```text
elapsed_s 898 queries 1570000 upserts 1438 payloads 1438 snapshots 15 VmRSS_KiB 15816
elapsed_s 900 queries 1574950 upserts 1442 payloads 1442 snapshots 15 VmRSS_KiB 15944
elapsed_s 900 queries 1575000 upserts 1442 payloads 1442 snapshots 15 VmRSS_KiB 15944
Mixed soak passed: 900 seconds, verified backups, payloads, upserts and searches.
```

## Indexed upload regression

The matrix handler passed while an actual collection exceeded the memory limit.
A diagnostic run sampled the same 1,024 IDs during ten 1,536-dimensional upserts.
Each request changed one coordinate and checked the indexed count and first vector.
The first upload reached 268,584 KiB. Replacements reached 56,340 KiB.
Row-local indexing reduced the first peak to 60,000 KiB. Replacements still exceeded the limit.
The compiler now transfers complete Board allocations during scope commit.
Records containing nested handles still require promotion.
The application releases each comparison's old vector before reading the next one.

The new gate checks the first, middle and last stored vectors after every request.
It uses the live index without disk storage. This check does not bound journal memory.
The separate recovery drill exercises disk storage.

## Directional link regression

A node had eight copies of a nearby vector and one slightly farther vector in another direction.
Choosing only by distance dropped the ninth point. The kernel now selects distinct directions before filling free slots.
The nearest rejected candidates fill those slots. Reverse pruning still receives a sorted list.

Before the change, both VM memory backends reported the following failure.

```text
FAIL near duplicates leave room for a different direction
     F001: assertion failed
```

The corrected graph passed the same test on the VM and native C11.

```text
PASS near duplicates leave room for a different direction
5 passed, 0 failed (native C11 via zig cc)
```

### Diagnostic subset

These checks used the first 10,240 vectors from DBpedia 100K and every fifth query.
The client computed exact cosine rankings using float64 values and checked ten neighbors for each query.
The server indexed every point before accepting search measurements. Both graphs used fourfold oversampling.

| M | Construction width | Search width | Previous hits | New hits | Possible hits |
| --- | --- | --- | --- | --- | --- |
| 16 | 128 | 64 | 9,735 | 9,778 | 10,000 |
| 16 | 128 | 128 | 9,894 | 9,920 | 10,000 |
| 64 | 512 | 64 | 9,990 | 9,990 | 10,000 |
| 64 | 512 | 128 | 9,998 | 9,998 | 10,000 |

Only the narrower graph improved here. The full comparison uses M 64.
The 100K recall blocker remains open.

## Scratch allocation and indexed uploads

The [full transcript](../../../../benchmarks/vector_db/results/soak.txt) records live memory during the mixed workload.
The same native binary passed ten indexed uploads and the restore drill.
This run predates independent page retirement and directional neighbor selection.
The executable SHA-256 was `b860f6d775bb26d6726c4285ef998975e6755f942c09bb2565bc3a9d421579bc`.
Live memory rose 4.40% from 15,096 KiB.

```text
elapsed_s 898 queries 1845000 upserts 1455 payloads 1455 snapshots 15 VmRSS_KiB 15760
elapsed_s 900 queries 1850000 upserts 1459 payloads 1459 snapshots 15 VmRSS_KiB 15760
elapsed_s 900 queries 1850000 upserts 1459 payloads 1459 snapshots 15 VmRSS_KiB 15760
Mixed soak passed: 900 seconds, verified backups, payloads, upserts and searches.
```
