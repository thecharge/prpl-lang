# Alpha.5 local HNSW review

The first measurements followed `452db99`. The current local checkpoint is `2ee944f`. Later changes remain under review.

## Candidate

The local GCC build uses `-std=c11 -O3 -march=native -lm -pthread`.
Its SHA-256 is `a0e441668d41d83cffc1b7ad41026f4369c73c953163656563479bfc813ff67f`.
The final compiler produced identical server C after the VM rollback fix.
Local logs live under `target/gauntlet/`. They are review evidence, not release receipts.

## Prefix and profiles

Run the following command using the runner's Python environment.
It compares 5,000 queries with independently computed cosine rankings for the first 10,000 rows.

```sh
OPENBLAS_NUM_THREADS=2 target/delivery/vector-runner/.venv/bin/python -B \
  benchmarks/vector_db/prefix_gate.py target/gauntlet/rows target/delivery/vector-runner
```

From `rows-prefix.log` for A5-372:

```text
rows=10000 upload=2.697609 upload_and_index=9.038361
%CPU NLWP
 518   20
queries=5000 ef=64 serial_rps=517.253 recall@10=0.995860 max_score_error=5.48024459e-09
```

A separate ranking experiment took 11.204766 seconds during concurrent tests. Its code was removed.
The restored server C matched the passing candidate byte for byte.

GDB sampled each phase for ten seconds. These are frame counts across threads, not percentages.
The construction sample includes overlapping uploads. Profiling times do not qualify the build.

| Construction frame | Samples | Search frame | Samples |
| --- | ---: | --- | ---: |
| estimate_gain | 215 | estimate_gain | 53 |
| dot_sq8 | 141 | dot_sq8 | 41 |
| mmap64 | 130 | product | 27 |
| walk_layer | 108 | walk_layer | 17 |
| pv_rec_new | 80 | strtod | 14 |

See `rowsIndex.top` and `rowsQuery.top` for full symbols.
Previously, each scratch allocation competed for shared budget credit.
Pool workers now reserve charged pages and refund unused bytes.
The pool plans neighborhoods against an immutable prefix. One writer still publishes reciprocal links in order.
Dense pinned lists use direct row pointers. Sparse upper layers and transactions can still use hash lookups.
Heap comparisons use native integer and double views. The traversal still creates result records.
Generation marks reset on rollover. The profiles still contain other memory clearing operations.

## Regression evidence

- A5-364 and A5-380 use `tests/language/native_scopes/main.prpl`. Both VM backends and native C11 passed all four tests.
- A5-365 uses `signed_storage.c` for rollover and nested reuse. The beam test checked all 512 ranks after 8,192 improvements.
- A5-369 ran 779 workspace tests with zero failures. See `workspace-rows.log`.
- A5-369, A5-371 and A5-379 passed `benchmarks/vector_db/verify.sh`, including native sanitizers and byte-identical traversal replay.
- The ten indexed uploads peaked at 36,796 KiB. Retained RSS went from 13,792 to 13,840 KiB.
- The crash drill recovered 511 surviving acknowledged points after one intentional deletion. The snapshot drill restored 10,000 rows.
- A5-370, A5-377 and A5-381 passed package shadowing, request step accounting and mutable builtin shadowing tests.
- A5-372 and A5-378 use `tests/hooks/test_vector_qualification.py` and `benchmarks/vector_db/test_status.mjs`.
- The prefix must pass before the 100K command starts. The receipt checker also validates serial results against raw reports.

## Comparison history

The first optimized build took 675.51 seconds and reached 98.138% recall at ef 64.
The intermediate batch build took 224.75 seconds, reaching 180.90 serial RPS and 98.830% recall.
These runs used different upload orders. They cannot isolate the cause of the recall difference.

## Final 100K comparison

The command below exited 1. A5-367 and A5-368 remain open.
The upstream adapter used M 64, construction width 512 and fourfold exact reranking.
The experiment defines ef 64 and 128 only.

```sh
ulimit -v 24414062
node benchmarks/vector_db/compare.mjs target/gauntlet/rows target/delivery/vector-runner 100K target/gauntlet/dbpedia-100k-10
```

| Engine | Clients | ef | Upload s | Upload and index s | Peak KiB | RPS | Recall@10 | Mean ms | P95 ms | P99 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| prpl | 1 | 64 | 37.867 | 208.795 | 1276276 | 213.556 | 98.740% | 4.666 | 5.805 | 6.231 |
| prpl | 1 | 128 | 37.867 | 208.795 | 1276276 | 163.702 | 99.630% | 6.09 | 7.493 | 8.111 |
| prpl | 100 | 64 | 37.867 | 208.795 | 1276276 | 975.547 | 98.740% | 97.089 | 126.466 | 206.902 |
| prpl | 100 | 128 | 37.867 | 208.795 | 1276276 | 710.459 | 99.630% | 134.678 | 190.837 | 273.321 |
| qdrant | 1 | 64 | 14.614 | 39.631 | 3009272 | 358.455 | 99.720% | 2.777 | 3.236 | 3.63 |
| qdrant | 1 | 128 | 14.614 | 39.631 | 3009272 | 301.124 | 99.942% | 3.307 | 3.896 | 4.358 |
| qdrant | 100 | 64 | 14.614 | 39.631 | 3009272 | 1267.143 | 99.720% | 62.042 | 81.133 | 99.777 |
| qdrant | 100 | 128 | 14.614 | 39.631 | 3009272 | 817.963 | 99.942% | 96.551 | 124.24 | 150.436 |

At 139 seconds, 70,593 rows were indexed. CPU averaged 478% across 20 threads.
The 10K prefix did not predict the full graph's recall.
Serial ef 64 missed 630 of 50,000 expected hits. The threshold allows 500 misses.
The higher width passed recall but cannot qualify ef 64.
The next diagnostic must separate missing graph candidates from losses during quantized ranking and exact reranking.

## Recall isolation after checkpoint 2ee944f

The original concurrent run lost 630 hits. Its in-memory graph did not survive shutdown.
These paired diagnostics use ordered batches of 1,024 rows and all 5,000 official queries.
They cannot assign causes to individual misses on the original graph.

Build the observer with `bash benchmarks/vector_db/recall/build.sh target/debug/prpl target/gauntlet/observer`.
Run the following commands with the benchmark environment.

```sh
R=target/delivery/vector-runner
G=target/gauntlet
PY=$R/.venv/bin/python
$PY -B benchmarks/vector_db/recall_diagnostic.py "$G/observer" "$R" "$G/misses-new.jsonl"
$PY -B benchmarks/vector_db/recall_attribution.py "$R" "$G/misses-new.jsonl"
$PY -B benchmarks/vector_db/recall_compare.py \
  "$R/datasets/dbpedia-openai-100K-1536-angular/dbpedia_openai_100K/tests.jsonl" \
  "$G/misses-baseline.jsonl" "$G/misses-new.jsonl"
```

The observer records base-layer visits separately from production search results.
Every missing baseline neighbor ranked within the exhaustive SQ8 top 40.

| Diagnostic | Seconds | Unvisited | Beam loss | Shortlist loss | Rerank loss | Recall@10 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline | 156.033 | 593 | 0 | 0 | 0 | 98.814% |
| Preserve alternate routes | 232.487 | 306 | 0 | 0 | 0 | 99.388% |

The second graph retained alternate routes until two closer neighbors covered the same direction.
The comparison recovered 364 neighbors, lost 77 and missed 229 in both runs.
Every missing neighbor still ranked within the exhaustive SQ8 top 40.
The paired test isolates pruning. It does not isolate publication order or immutable prefixes.
See `misses-{baseline,two}.jsonl` and `attribution-{baseline,two}.log` under the local evidence directory.

## Parallel planning before segmentation

The generated worker check found parallel quantization, planning, reverse replacements and two scoring loops.
The instrumented prefix in `async3-prefix.log` measured 1.789005 seconds for upload and 9.045063 seconds through indexing.
It achieved 440.168 serial RPS at 99.872% recall. The four-second gate failed.
The following inclusive times overlap. HTTP handler timing excludes network reads and JSON tokenization.

```text
stage calls inclusive_ns mean_us
ingest.http 10 174072571 17407.257
ingest.parse 10 13798883 1379.888
ingest.quantize 617 220454909 357.301
ingest.slab_write 10 104788795 10478.879
index.plan_neighbors 617 3967451528 6430.229
index.publish_edges 617 3277510296 5312.010
search.parse_query 5000 9956390 1.991
search.walk_layer 5000 7436891609 1487.378
search.rerank 5000 1062561502 212.512
```

## Segmented candidate after 2ee944f

The candidate failed the four-second prefix gate. The 100K comparison remains blocked.
The first 10,000 DBpedia vectors produced four misses across 50,000 expected hits.
The following output comes from `target/gauntlet/norms-prefix.log`.
Stage times include nested calls. The HTTP handler begins after socket decoding.

```text
SHA256 0127431240ffcc7c63de892df3cf2a732fcc3067112df41d6e5e53863991d13b
rows=10000 upload=1.823543 upload_and_index=7.070878
%CPU NLWP
 549   21
queries=5000 ef=64 serial_rps=388.073 recall@10=0.999920 max_score_error=5.48024459e-09
stage calls inclusive_ns mean_us
ingest.http 10 175733155 17573.316
ingest.parse 10 14590782 1459.078
ingest.quantize 596 197713904 331.735
ingest.slab_write 10 104603548 10460.355
index.plan_neighbors 596 2627827133 4409.106
index.publish_edges 596 2217385191 3720.445
search.parse_query 5000 13796676 2.759
search.walk_layer 5000 8686256739 1737.251
search.rerank 5000 1037145290 207.429
10K qualification failed
```

The generated server submitted six worker loops without ordered fallback.
These handle quantization, planning, reverse replacements, two scoring loops and segment search.
Segment graphs own separate boards. The maintenance thread still publishes changes under the writer lock.
Planning and publication took 4.845 seconds together. Segment ownership during publication remains unresolved.
The paired kernel emitted AVX-512 `vpmaddwd`. Traversal buffers still use arena storage.
Decimal inputs outside the exact fast paths still use the standard conversion fallback.

### VM and native evidence

The earlier pinned workspace run passed 781 tests before the packed argument change.
The packed argument regression failed before that change. All 71 VM tests then passed.
The optimized VM failed the upload, crash and restore drills during ingestion.
The scripts now require all three VM drills in addition to the native checks.
See `target/gauntlet/packed-vm-{memory,chaos,backup_drill}.log`.

```text
Incomplete indexed upload 1 sampled peak VmRSS KiB 67468
Error: server exit=2 signal=null fault=F006
```

The VM exceeded its evaluation budget. No recovery claim follows from an interrupted setup.
The large upload exceeded 45 MiB before completion. Retained drift remains unknown.

### Final local checks

The updated workspace passed 783 tests with zero failures. See `target/gauntlet/packed-workspace.log`.
The final compiler generated identical C11 to the measured server.
The C source SHA-256 was `79b6b15cdcf7ea003addededacc3604586d5e554b7b2a35b77515e4e5c4cb33f`.
Native ASan and UBSan covered segment counts, filtered rankings, and interrupted upserts.
The native snapshot drill recovered 10,000 rows and rejected a corrupt upload.
Native indexed uploads peaked at 37,852 KiB. Retained RSS rose 0.69% across ten requests.

```text
Indexed upload 1 VmRSS KiB { peak: 37852, retained: 16792 }
Indexed upload 10 VmRSS KiB { peak: 34896, retained: 16908 }
SIGKILL during upsert: 512 acknowledged, 1 deleted, 511/511 recovered. Exact Recall@10=1.0. No API key in logs or journal.
```

Next, preserve transaction rollback while assigning each graph to one writer.
Measure simultaneous segment publication before repeating the prefix gate.
The VM needs bounded request processing that preserves step accounting and durable acknowledgment order.
Do not start other suites or publish this candidate.


## Adaptable storage review on local main

The candidate failed qualification. The 100K comparison remains blocked.
The prior table describes an earlier build. This section records the latest measured executable.
The generated C11 SHA-256 was `9bfb26f0003febb50f7d57550b642b91bd863782cd52733fe808b6eb32733120`.

| Measurement | Previous | Current | Required |
| --- | ---: | ---: | ---: |
| 10K upload, seconds | 1.823543 | 1.288450 | Included below |
| 10K upload and indexing, seconds | 7.070878 | 7.196969 | <4 |
| Planning and publication, active seconds | Not measured separately | 4.995116035 | <1.5 |
| 10K serial RPS at ef 64 | 388.073 | 409.233 | ≥360 |
| Recall at ten | 99.992% | 99.992% | ≥99% |
| Native indexed upload peak, KiB | 37852 | 37788 | <46080 |
| Native retained drift | 0.69% | 0.72% | <5% |
| VM first incomplete upload peak, KiB | 67468 | 61308 | <46080 |
| VM memory, chaos and backup | F006 | F006 | All pass |
| Text fixture rows per block | Unmeasured | 80/12 | Reuse after last deletion |
| DBpedia deduplication ratio | Unmeasured | Unmeasured | Measure on the workload |
| 100K build, RSS, serial and parallel RPS, recall | No matched candidate | Blocked | A5-405 and A5-406 |

The fixture exercises repeated text values. It cannot establish savings for payload keys or entire schemas.
The VM journal shares blocks. Ordinary reads can still copy records. C11 retains detached loans until their owning scope ends.
The exclusive policy handles dense keys directly. It does not give every temporary array unique ownership.
The server uses the policies for graph rows, point tables and field metadata.

### How to reproduce

Use the prefix command in `benchmarks/vector_db/README.md`. Record a new trace for each run.
The client closes its status connection before computing exact rankings. Search includes the new connection cost.
An earlier attempt hit a broken pipe after the idle deadline. No query reached the server on that attempt.
The new check counts overlapping index intervals once. It rejects serialized planning and publication.
Socket reads cover body refills. Remaining decode time includes tokenization, validation and allocation.
Do not add nested spans or attribute all upload time to the decoder.

```text
SHA256 9b40cb8f2f74618d68ea7d7dbc723dac3108c9a5555b619241b82fea8d3dcfb1
client_batch_encoding_ns 325440967
rows=10000 upload=1.288450 upload_and_index=7.196969
%CPU NLWP
 531   21
queries=5000 ef=64 serial_rps=409.233 recall@10=0.999920 max_score_error=5.48024459e-09
stage calls body_bytes socket_read_ns remaining_decode_ns
http.decode_body 5000 164907241 130796071 697520791
http.decode_put 11 194259425 29884627 522309382
stage calls inclusive_ns mean_us
ingest.http 10 181285013 18128.501
ingest.parse 10 14904103 1490.410
ingest.quantize 596 195920480 328.726
ingest.slab_write 10 109448456 10944.846
index.plan_neighbors 596 2593964883 4352.290
index.publish_edges 596 2401151152 4028.777
search.parse_query 5000 13662167 2.732
search.walk_layer 5000 8443156149 1688.631
search.rerank 5000 752658711 150.532
index_active_ns 4995116035 plan_publish_overlap_ns 0
10K qualification failed: indexing time or concurrency
```

### Checks and remaining work

The corrected workspace passed 787 tests with zero failures. See `target/gauntlet/options-workspace.log`.
Both server execution modes passed three tests. Both kernel modes passed six tests.
The proof covers the clamp only. The spelling check used the absolute path to the package dictionary.
The browser test covered playback, mobile layout, download and editable WASM search.

```text
canonical
Spell check passed: 0 issue(s) across 1 file(s).
canonical
Spell check passed: 0 issue(s) across 1 file(s).
PASS dense numeric keys keep distinct sparse and text keys
PASS shared snapshots survive changes and failed scopes
PASS interned values survive eviction and rollback
3 passed, 0 failed, in both memory backends
tiers: unit 3, integration 0, e2e 0
PASS dense numeric keys keep distinct sparse and text keys
PASS shared snapshots survive changes and failed scopes
PASS interned values survive eviction and rollback
3 passed, 0 failed (native C11 via zig cc)
F005: board.open expects a name or an options record with storage set to exclusive, cow or dedup (line 4)
F005: board.open expects a name or an options record with storage set to exclusive, cow or dedup (line 4)
F005: board.open expects a name or an options record with storage set to exclusive, cow or dedup (line 0)
F005: board.open expects a name or an options record with storage set to exclusive, cow or dedup (line 0)
Exclusive storage reused. Shared storage detached. 80 text rows used 12 blocks.
Segment settings, global ties, deletion and replacement passed on 1, 3, 4 and 8 segments.
Invalid exclusions: 48 requests rejected. All points, vectors and payloads unchanged.
Indexed filters matched exhaustive rankings before and after updates. Threshold 100
Invalid exclusions: 48 requests rejected. All points, vectors and payloads unchanged.
Indexed filters matched exhaustive rankings before and after updates. Threshold 1
SIGKILL during upsert: 512 acknowledged, 1 deleted, 511/511 recovered. Exact Recall@10=1.0. No API key in logs or journal.
Durable upserts: 2500
Durable upserts: 5000
Durable upserts: 7500
Durable upserts: 10000
Snapshot #1 SHA-256: 2dc0d4bcb7a72ecc4c74ebfae3cbee41153fae1719efdd4e76169ef3f2170b7e
Snapshot download bytes=2248461 VmRSS KiB baseline=49800 peak=51076 retained=49932
Restored 10000 vectors and payloads, reversed 1000 deletes and 500 overwrites, removed 500 additions. Exact Recall@10=1.0 (60/60).
One-byte corruption: HTTP 400. All 10000 rows and index unchanged.
Snapshot download bytes=2249246 VmRSS KiB baseline=50980 peak=51116 retained=51116
Cold restore after data directory removal: both collections, 10001 points and integer index recovered.
Indexed upload 1 VmRSS KiB { peak: 37788, retained: 16768 }
Indexed upload 2 VmRSS KiB { peak: 34820, retained: 16796 }
Indexed upload 3 VmRSS KiB { peak: 34816, retained: 16824 }
Indexed upload 4 VmRSS KiB { peak: 34868, retained: 16844 }
Indexed upload 5 VmRSS KiB { peak: 35076, retained: 16860 }
Indexed upload 6 VmRSS KiB { peak: 34880, retained: 16872 }
Indexed upload 7 VmRSS KiB { peak: 34896, retained: 16880 }
Indexed upload 8 VmRSS KiB { peak: 34868, retained: 16884 }
Indexed upload 9 VmRSS KiB { peak: 34904, retained: 16884 }
Indexed upload 10 VmRSS KiB { peak: 34988, retained: 16888 }
```

The VM passed the small background indexing check. All three required VM drills failed before completion.

```text
Background indexing, query visibility, retry, replacement and deletion passed. 47
Incomplete indexed upload 1 sampled peak VmRSS KiB 61308
Error: server exit=2 signal=null fault=F006
Error: server exit=2 signal=null fault=F006
Error: server exit=2 signal=null fault=F006
```

An independent VM sample showed 36,100 KiB idle RSS. File mappings accounted for 28,692 KiB.
The idle loop now polls between maintenance callbacks. A single callback can still exceed the unchanged step limit.
The default synchronous upload still performs indexing inline. Durable requests publish the journal before replying.
The current implementation does not prove separate durable slab publication or bounded restart replay.

The maintenance callback takes the server writer lock in `crates/prpl-backend-c11/c_src/http_pool.c`.
The lane loop in `examples/vector_db/server/indexing.prpl` still calls each segment in order.
The native journal changes board handles during a transaction. Parallel writers require private overlays and atomic publication.
Verify fault rollback and reader visibility before qualifying concurrent writers. Keep all VM budgets unchanged.

## Concurrent segment and VM review, 2026-12-18

Local main remains unqualified. Keep the existing budgets, HNSW parameters, durability rules and deadlines.
Run the unchanged 100K comparison only after the prefix and all three VM drills pass.

The native pool gives each segment a private overlay during construction.
Workers read a pinned prefix and build independent edge changes.
One short writer section checks the revision and commits the group.
This still serializes final publication. Full independence and rollback during promotion remain unproven.

The sanitizer probe reported the following result.

```text
Two concurrent writers. Readers saw the old epoch. Fault rolled back both. Retry published both.
```

The previous prefix took 7.196969 seconds with no overlap.
The isolated prefix below ran after the VM drill stopped.
The storage ratio counts logical writes per distinct allocation request after interning.
It does not measure physical RAM compression. This dataset supplies no payload schema entries.
The separate input measurement compares every byte of each f32 row outside the timer.

```text
SHA256 a9211ddab3d6d0b18accbf925f7cc25d17d9f63d17f9d575e6a6f92cfa1956c5
schema_dedup rows=0 unique_types=0 ratio=N/A
client_batch_encoding_ns 348649833
rows=10000 upload=1.253724 upload_and_index=4.881083
%CPU NLWP
 798   21
queries=5000 ef=64 serial_rps=423.547 recall@10=0.999920 max_score_error=5.48024459e-09
storage_writes cow=10000 intern=0 intern_hits=0 dedup_ratio=1.000000
vector_storage rows=10000 distinct_inputs=10000 input_duplicate_ratio=1.000000
stage calls body_bytes socket_read_ns remaining_decode_ns
http.decode_body 5000 164907241 125148060 686898747
http.decode_put 11 194259425 43441168 591648409
stage calls inclusive_ns mean_us
ingest.http 10 172850119 17285.012
ingest.parse 10 11682889 1168.289
ingest.quantize 624 857099908 1373.558
ingest.slab_write 10 104430710 10443.071
index.plan_neighbors 624 9429769689 15111.810
index.publish_edges 624 2930449676 4696.233
search.parse_query 5000 11832785 2.367
search.walk_layer 5000 8268852682 1653.771
search.rerank 5000 609653084 121.931
index_active_ns 3405832269 plan_publish_overlap_ns 366473734
10K qualification failed: indexing time or concurrency
```

Durable upserts defer graph work. The journal stores the original operation and publishes its head before acknowledgment.
A separate durable slab remains unverified. Restart replays one journal operation per callback.
A single operation can still contain many rows. Cold snapshot import also needs bounded replay.
Native workers finish rebuilding after restore before admitting more requests.
Cooperative VM workers return to polling between points. Ordinary synchronous uploads fence subsequent reads.

The VM packed signed rows passed the wide replacement and rollback test.
One point still exceeds the VM step budget during the scalar product in kernel/hnsw_sq8.prpl.
Split traversal into resumable work within each point. Preserve the step budget and charge all work.
Reduce the live decoder and retained board footprint before repeating qualification.

### VM evidence

```text
Incomplete indexed upload 1 sampled peak VmRSS KiB 74256
Error: server exit=2 signal=null fault=F006 line=59
SIGKILL during upsert: 512 acknowledged, 1 deleted, 511/511 recovered. Exact Recall@10=1.0. No API key in logs or journal.
Durable upserts: 2500
Durable upserts: 5000
Durable upserts: 7500
Durable upserts: 10000
Snapshot #1 SHA-256: bb47fb2ebb019b1c8c4106cefc143488c732f9876e14f714d0826b9b0d121e40
Snapshot download bytes=2197262 VmRSS KiB baseline=66048 peak=66048 retained=66048
Restored 10000 vectors and payloads, reversed 1000 deletes and 500 overwrites, removed 500 additions. Exact Recall@10=1.0 (60/60).
One-byte corruption: HTTP 400. All 10000 rows and index unchanged.
Snapshot download bytes=2198043 VmRSS KiB baseline=80216 peak=80216 retained=80216
Cold restore after data directory removal: both collections, 10001 points and integer index recovered.
```

### Native evidence

```text
Indexed upload 1 VmRSS KiB { peak: 32056, retained: 20776 }
Indexed upload 2 VmRSS KiB { peak: 38804, retained: 20588 }
Indexed upload 3 VmRSS KiB { peak: 38796, retained: 20556 }
Indexed upload 4 VmRSS KiB { peak: 38564, retained: 20448 }
Indexed upload 5 VmRSS KiB { peak: 38632, retained: 20360 }
Indexed upload 6 VmRSS KiB { peak: 38508, retained: 20364 }
Indexed upload 7 VmRSS KiB { peak: 38384, retained: 20340 }
Indexed upload 8 VmRSS KiB { peak: 38568, retained: 20308 }
Indexed upload 9 VmRSS KiB { peak: 38544, retained: 20184 }
Indexed upload 10 VmRSS KiB { peak: 38344, retained: 20104 }
SIGKILL during upsert: 512 acknowledged, 1 deleted, 511/511 recovered. Exact Recall@10=1.0. No API key in logs or journal.
Durable upserts: 2500
Durable upserts: 5000
Durable upserts: 7500
Durable upserts: 10000
Snapshot #1 SHA-256: 2dc0d4bcb7a72ecc4c74ebfae3cbee41153fae1719efdd4e76169ef3f2170b7e
Snapshot download bytes=2248461 VmRSS KiB baseline=27556 peak=27760 retained=27852
Restored 10000 vectors and payloads, reversed 1000 deletes and 500 overwrites, removed 500 additions. Exact Recall@10=1.0 (60/60).
One-byte corruption: HTTP 400. All 10000 rows and index unchanged.
Snapshot download bytes=2249246 VmRSS KiB baseline=53076 peak=53216 retained=53216
Cold restore after data directory removal: both collections, 10001 points and integer index recovered.
```

The native ASan and UBSan runs covered partition faults, indexing, segment changes, filters and crash recovery.
See target/gauntlet/ledger-san-*.log and target/gauntlet/ledger-storage.log.
All 96 focused Rust tests passed. The full workspace remains unqualified on this revision.

## Local Suite 1 review, 18 December 2026

Keep all gate thresholds, timeouts, VM budgets, durability rules and search parameters unchanged.
No commit, tag, publication or 100K comparison is authorized by this result.
The one diagnostic trace is in [lock-wall.txt](../../../benchmarks/vector_db/results/lab/lock-wall.txt).
Ten replies preceded admission. The catalog writer accumulated 118,739,650 ns waiting across 170 acquisitions.
The memory-only run performed no journal writes. Condition sleep includes idle workers.

### Changes checked locally

- A5-436 schedules admitted appends after promotion and before sending the reply.
  A rollback socket test verifies no admission, read fence or response.
  ASan/UBSan and TSan checked 32 uploads, 64 paired reads and searches, and 1,025 indexed points.
- A5-438 permits effect-checked float array workers. Generated C dispatches scaling, quantization, planning and reciprocal updates.
  Adjacent signed-byte products now share a packed input. Unequal lengths still report F005.
- A5-437 stays open. Each detached segment prepares a private directory and resolves transfers outside the catalog lock.
  A shared epoch barrier still joins writers before swapping roots. The fallback path still pins the catalog during maintenance.
  The bounded scheduler coalesces notifications. The point slab retains work beyond the captured segment groups.
- The VM drills ran before the native paired product change. No VM code changed.
  The VM memory drill peaked at 43,536 KiB and grew from 43,392 to 43,536 KiB.
  The native memory drill peaked at 42,456 KiB and fell from 24,236 to 23,552 KiB.
  Both restored 511/511 acknowledged points and 10,000 snapshot rows. Both rejected a corrupted snapshot with HTTP 400.
  The 45 MiB limit applies to indexed uploads. Snapshot recovery used more memory.
  A5-439 remains open until all receipts share a candidate identity.

### Failed prefix gate

The [native timing receipt](../../../benchmarks/vector_db/results/lab/prefix.txt) includes the executable digest.
The [earlier receipts](../../../benchmarks/vector_db/results/lab/pre-queue/) remain separate.
The concurrent span counts come from the same raw OTel events. They include scheduling waits.

```text
rows=10000 upload=1.458029 upload_and_index=4.451521
%CPU NLWP
 838   21
queries=5000 ef=64 serial_rps=422.105 recall@10=0.999920 max_score_error=5.48024459e-09
index_active_ns 3554725813 plan_publish_overlap_ns 894488630
concurrent_index_spans 1 elapsed_ns 346980392
concurrent_index_spans 2 elapsed_ns 383103356
concurrent_index_spans 3 elapsed_ns 607764682
concurrent_index_spans 4 elapsed_ns 2216877383
index_handler_overlap_ns 206495469
10K qualification failed: indexing time or concurrency
```

Planning and publication occupied 11.804 summed segment seconds.
Perfect overlap at those durations would take 2.951 seconds across four segments.
The observed total exceeded four seconds. Active indexing exceeded 1.5 seconds.
Measure planning and publication work separately from barrier waits before changing scheduling again.
Preserve fault rollback across segment cutover. Require A5-440 before A5-441.

### Verification after the native code generation change

Three test launches returned `ExecutableFileBusy` before any program started.
The C11 unit tests now use the same bounded launch helper as integration tests.
Only process creation retries a busy executable. The helper never repeats program execution.
The full rerun produced the following aggregate from `target/gauntlet/paired-workspace.log`.

```text
workspace passed 797 failed 0 ignored 0
Ownership violations: 0
Complexity violations: 0
File length violations: 0
Change 'deliver-prpl-beta' is valid
```

Generated native C matched the sanitizer input byte for byte.
ASan/UBSan tests covered signed vectors, parallel publication, CRUD, filters, authentication, archives, indexing and kill recovery.
TSan ran the concurrency probes with deadlock detection.
The site build reported 404 files and zero broken links.
Chromium verified the recorded search, video controls, overlap chart, archive and editable WASM example.
A5-440 remains blocked. No new 100K results, router comparison or later suite qualifications exist for this build.
