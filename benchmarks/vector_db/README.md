# Check vector search

## About This Example

`prpl-vectordb` is a zero-GC vector search engine written in [PRPL](https://prpl.sndv.xyz/). It shows bounded arenas (`mem.limit`), SIMD distances, and `cap` concurrency.

### Compatibility & Trademarks
- **API Compatibility:** This engine implements a subset of the Qdrant REST API. Test it directly with official `qdrant-client` SDKs.
- **Independence:** This is an independent PRPL showcase. It has no affiliation with or endorsement by Qdrant Solutions GmbH. "Qdrant" is a trademark of Qdrant Solutions GmbH.
- **License:** Source code uses the MIT License. This repository includes no Qdrant `.proto` or OpenAPI files.

**Transport scope.** This example serves REST only. Set `prefer_grpc=False` in the Python client.
It includes no Qdrant protocol or OpenAPI files. The conditional license note above does not apply.

## Run locally

Prepare the pinned runner below. Then run the local gate from the repository root on Linux.

```sh
bash benchmarks/vector_db/verify.sh "$PWD/target/debug/prpl"
node web/test_vector_db.mjs
```

The gate extracts the downloadable workspace and compares it with the original files.
It tests the VM, native code and instrumented C11.
The upload test checks three requests with 1,024 vectors each. Each vector has 1,536 dimensions.
The handler validates the matrix and sums both ends of each row. This test measures decoding only.
The stateful C11 gate replaces a full matrix ten times and reads each replacement through a separate request.
It samples live Linux RSS every two milliseconds and after each read. Each peak must stay below 45 MiB.
The last retained sample must stay within five percent of the first.
The indexed upload test applies both limits to a live collection without a journal.
Each of ten requests writes 1,024 vectors with 1,536 dimensions and changes one coordinate.
The test checks the indexed count and reads back three complete vectors after each upload.
Separate recovery tests use disk storage. The upload memory limit does not cover journal serialization.
The Ring gate measures live RSS after 100,000 and one million record pushes.
The worker trace opens 16 connections at short intervals. Each worker must handle four connections.
The test repeats after closing the first group. One connection then carries 1,000 verified searches.
The responding worker must make zero mapping calls. The process must make fewer than 50.

The official client tests unsigned IDs, UUIDs, pagination, payload changes, index updates and collection deletion.
The restart test kills a writer during an upload. It checks acknowledged points against independently computed cosine rankings.
The cleanup test interrupts journal retirement and checks a neighboring collection after restart.
The backup drill uses disposable local data. It verifies all 10,000 rows after restore and after a corrupted upload.
It compares six exact searches against independent cosine rankings. It then rebuilds two collections from a full snapshot.
A second test restores a local archive larger than the HTTP body limit.
It checks live memory during replay and verifies the neighboring collection.
The interruption tests kill the server during multipart upload and at each atomic publication step.
Restart must keep unrelated files, remove unfinished uploads and verify every listed backup.
Use one process per private storage directory. Keep imported snapshots separate from reserved journal and temporary names.
The server locks that directory before replay or cold restore. A second writer fails before changing data.
The operating system releases the lock after a crash. Use a local filesystem with advisory locking.
Keep a trusted checksum separately. PRPL snapshots use a different file format from Qdrant binary snapshots.

Run the drill with `node benchmarks/vector_db/backup_drill.mjs path-to-vector-server`.

## Run the upstream comparison

Use an empty directory for the runner. Its adapter deletes collections.
The launcher starts its own local server and stops it after testing.
Use the unchanged upstream qdrant_native REST adapter. Its fixed port 6333 must be free.

```sh
bench="$PWD/benchmarks/vector_db"
runner="$PWD/target/delivery/vector-runner"
git clone https://github.com/qdrant/vector-db-benchmark.git "$runner"
git -C "$runner" checkout 5ab2a9a4ec1c4a9f1a8191b491ba6213c5cfd4af
git clone https://github.com/qdrant/qdrant-client.git "$runner/client"
git -C "$runner/client" checkout f003e6c525f60afa883a712c24dc32c0c3782ce0
uv venv --python 3.12 "$runner/.venv"
(cd "$runner" && uv pip install --no-cache ./client elasticsearch==9.5.0 h5py==3.16.0 ipdb==0.13.13 jsons==1.6.3 opensearch-py==3.2.0 pgvector==0.5.0 'psycopg[binary]==3.3.4' pymilvus==2.6.6 redis==5.3.1 tqdm==4.70.0 typer==0.27.1 weaviate-client==4.22.0)
target/debug/prpl build --optimize examples/vector_db/server/mini_qdrant_server.prpl -o target/delivery/vector-native
(ulimit -c 0 && ulimit -v 24414062 && node "$bench/run.mjs" target/delivery/vector-native "$runner")
```

The fixture generator computes exhaustive cosine rankings for 32 queries over 128 points per dimension.
The verifier recomputes each ranking and checks fresh upload and search reports.
Each dimension must reach 1,000 requests per second with perfect Recall at ten.
The graph uses M of 8, construction width of 32 and search width of 64.

## Historical observations before runtime remediation

The results directory holds three PRPL runs and one Qdrant run per dimension. PRPL ran on the host. Qdrant 1.16.0 ran in Docker.
Both used REST on this machine. These short runs cannot establish sustained throughput or production readiness.

| Dimensions | PRPL requests per second | Qdrant requests per second | Recall at ten for both |
| --- | ---: | ---: | ---: |
| 5 | 36.87 to 38.36 | 1112.50 | 1.0 |
| 7 | 31.62 to 33.40 | 1267.42 | 1.0 |

These earlier runs missed the speed target. DBpedia, durable writes and the day-long memory test remain open.

## Native regression after packing

The December 17 reports at 19-27 include a failed 5D run at 989.41 requests per second.
Native integer formatting then changed. The 19-30 reports recorded 1,560.83 on 5D and 1,575.97 on 7D.
Both runs returned the correct ten neighbors for every query.
These small fixtures measure regressions. Use matched DBpedia results for comparisons.

## Measure shared reads on Linux

Install strace and reserve four logical CPUs. Run the local gate above.
The test pins only its child server. It compares one and four CPUs with 16 and 100 persistent clients.
Each run checks 1,000 responses against exhaustive cosine rankings over 512 five-dimensional points.
The trace starts after ingestion and warmup. It covers both search routes and all server threads.
The test rejects missing traffic, incorrect results, 50 combined mappings or more, and missing speedup.

Native HTTP handlers can declare read_routes as a list of method and path patterns.
An asterisk matches one nonempty path segment. Unlisted routes take the writer lock.
Use this option only for handlers that read shared state through Boards or Rings.
Keep other mutable globals and external side effects out of these handlers.
Writes to shared Boards and Rings on read routes fail. Request-local handles remain writable.
The VM processes requests sequentially. Bounded native listeners also serialize handler admission.

## Check background work

The optional HTTP setting `maintenance` accepts a function without arguments.
Return true to schedule more work. Return false when the queue is empty.
Native workers release the writer lock between calls. The VM finishes the work before accepting another connection.
The indexing test queries pending rows, retries an edit and checks the final graph.
It also kills the native process during construction and compares every recovered row.
Both scaling and memory measurements wait for all graph links.

## Replay and distribution

Run `prpl run --vm examples/vector_db/replay/main.prpl` to print the recorded graph traversal.
The delivery gate extracts the site archive. It compares VM and optimized output with results/traversal.jsonl.
Run `node web/render_vector_db.mjs` after rebuilding the site. Chromium and FFmpeg produce media/hnsw.mp4.
Rebuild the site again and run `node web/test_vector_db.mjs` to test the published files.
The Linux archive includes vector_db.zip. The installer copies it to share/prpl/examples under your installation directory.

Prepare the pinned runner before running the integrated gate. The gate checks all 78 Python source files.
It rebuilds the native server from the download and requires fresh reports from the runner.
The delivery receipt binds the examples gate to the compiler digest and clean Git revision.
This regression does not qualify DBpedia, persistence, payload indexes or production traffic.

## Incremental writes

The native suite inserts three batches of 512 seven-dimensional points into one collection.
It checks each batch boundary and replaces a point without growing the collection.
An invalid second row must leave the first row unchanged. Both optimized and sanitized servers run these checks.
The official Python client also tests collection creation, both upload formats, query and removal with wait=true.
The crash test kills a server during another batch. It checks every surviving point against exhaustive rankings after restart.

## Indexed filters

The local gate checks keyword matches, integer ranges and float ranges after indexed replacements and deletions.
The same input exercises both planners. Threshold 100 selects direct scoring. Threshold 1 selects filtered graph traversal.
The tests compare every returned identifier and its rank with an independent calculation.
The crash test also verifies the recovered index. See results/indexed.txt for the recorded output.

## Check the first 10,000 rows

Use the same DBpedia files and runner environment as the full comparison.
Build the server from the repository root. Choose a new trace filename each time.

```sh
runner=target/delivery/vector-runner
"$PRPL_BIN" build --optimize examples/vector_db/server/mini_qdrant_server.prpl -o target/vector-server
OPENBLAS_NUM_THREADS=2 "$runner/.venv/bin/python" -B benchmarks/vector_db/score_gate.py target/vector-server "$runner"
OPENBLAS_NUM_THREADS=2 "$runner/.venv/bin/python" -B benchmarks/vector_db/prefix_gate.py \
  target/vector-server "$runner" target/prefix-spans.jsonl
```

The score check samples 128 queries across the complete file. It sorts every cosine score for the first 10,000 points.
Exact search must match all ten IDs in order. Packed search must recover at least 99% of those neighbors.
Both paths must return scores within one millionth of a scalar sum. The timed run starts a fresh process.

The test computes exact cosine rankings for 5,000 queries against those rows.
Each query requests ten points at search width 64. One wrong neighbor counts as one miss.
The test requires at least 99% recall and 360 requests per second.
Upload and indexing must finish under four seconds. The process must use at least 350% CPU.
Neighbor planning and publication must overlap. Their combined active time must stay below 1.5 seconds.
Count simultaneous spans once. The maximum absolute score error is 0.000001.
The [native run](results/lab/prefix.txt) missed four neighbors and returned 422.105 responses per second.
Upload and indexing took 4.452 seconds. Active indexing took 3.555 seconds. Both exceeded their limits.
The [VM memory drill](results/lab/vm.txt) completed ten indexed uploads and peaked at 43,536 KiB.
The [native memory drill](results/lab/native.txt) peaked at 42,456 KiB.
These memory tests use different data and indexing settings from DBpedia.
Use disposable data. The database has not passed production qualification.

Read the nine timing groups with `python3 -B benchmarks/vector_db/stage_times.py target/prefix-spans.jsonl`.
The handler starts after HTTP decoding. Worker time can overlap across threads.
Each segment prepares an inactive directory outside the catalog lock.
Workers still join before publishing a group under the writer lock.
Each `concurrent_index_spans` row counts time at one level of concurrency.
Open spans include time waiting for workers. They do not measure processor use.

## Qualify the 100K comparison

The first December 17 test failed during PRPL ingestion. Do not use this build for production data.
Qdrant imported the dataset in 41.04 seconds. Upload alone took 16.03 seconds.
PRPL exceeded the upstream HTTP timeout repeatedly. We stopped the run after 180 seconds without a search report.
See [the runner output](results/dbpedia-100k/progress.txt) and [four Qdrant runs](results/dbpedia-100k/qdrant-rest-sq8-m64-ef512.json).

The [next recorded comparison](results/dbpedia-100k/maintenance/progress.txt) used background indexing.
PRPL accepted all 100,000 points in 43.90 seconds. Qdrant accepted them in 13.96 seconds.
These times exclude graph construction. PRPL stopped after the last confirmed sample of 73,501 indexed vectors.
Only [Qdrant](results/dbpedia-100k/maintenance/qdrant-rest-sq8-m64-ef512.json) completed the search measurements in that comparison.

The [next import](results/dbpedia-100k/beam/progress.txt) completed for both engines. PRPL missed the 0.99 recall target.
PRPL took 3,064.33 seconds including indexing. Qdrant took 43.70 seconds.
Compare [PRPL](results/dbpedia-100k/beam/prpl-rest-sq8-m64-ef512.json) with [Qdrant](results/dbpedia-100k/beam/qdrant-rest-sq8-m64-ef512.json) at the same search width.
The benchmark page reads the recorded measurements and checks each value against the runner output.
These results predate the graph connectivity fix.

Prepare the pinned runner above and a local Docker daemon. Reserve port 6333.
Use the upstream dataset registry to download dbpedia-openai-100K-1536-angular into the runner.
The qualifier checks both extracted files against known hashes. Use the exact Linux release compiler.
Run from a clean checkout. The command starts its own disposable Qdrant server and local PRPL server.

```sh
python3 -B scripts/vector_qualification.py qualify "$PRPL_BIN"
python3 -B scripts/vector_qualification.py verify "$PRPL_BIN"
```

Both servers use REST, cosine similarity, M 64, construction width 512 and fourfold oversampling.
The runner splits each 1,024-point batch into two HTTP requests. It uses 16 upload workers.
Each run tests search widths 64 and 128 with one and 100 clients.
Upload must take under ten seconds. Upload and indexing together may take at most 39.6 seconds.
Peak resident memory must stay within 1.6 GiB. Every search run needs at least 99% recall.
At width 64, one client must reach 360 requests per second.
With 100 clients the target rises to 1,270 requests per second.
The comparison selects the highest throughput meeting each recall target for each client count.
Latency values in the JSON reports use seconds. Peak memory uses live RSS samples every 50 milliseconds.
The filtered tests reuse all 100,000 vectors and 5,000 queries.
Each point gets an integer bucket equal to its row number modulo 1,000.
The three ranges select exactly 10%, 1% and 0.1% of the points.
The generator computes cosine ground truth for each range. The upstream reader checks every selected ID.
If Linux reports at least 16 GiB available, prepare the upstream 1M dataset too.
The official 1M archive contains 975,000 vectors and 5,000 queries. Each vector has 1,536 coordinates.
Keep both extracted files unchanged. The gate checks their SHA-256 hashes before and after the benchmark.
The gate then requires both engines to complete the 1M comparison.

The mixed test runs at least 900 seconds and requires 50,000 or more searches.
It overlaps searches with durable upserts, payload changes and checksummed backups on 2,048 seven-dimensional points.
It samples live memory every minute and every 5,000 queries.
The [latest local samples](results/soak.txt) generate the workload numbers on the benchmark page.
The soak alone cannot qualify a release.

Stage three rejects missing or altered local receipts. Run qualification again when HEAD or the compiler changes.
Production remains blocked until both engines finish the comparisons and the sustained workload passes.

### Journal checks

New journal records include a SHA-256 checksum over the sequence, method, path and document.
The server verifies these fields during recovery and snapshot creation.
Older records lack checksums. The first upgraded write records where mandatory verification starts.
Keep storage private. Checksums detect damaged records but cannot authenticate a writer with directory access.

## Trace queue admission and worker waits

The [instrumented run](results/lab/lock-wall.txt) predates the queue changes.
All uploads use the first receive event as their time origin.
All segment timestamps use that same origin.
The first 32 jobs inserted rows individually. They did not call the batch planning or publication functions.
The trace labels these fields `bootstrap`.

The catalog protects board operations. This memory-only test did not use the journal.
Lock counters sum time across threads. Condition waits include idle time and reacquisition.
The trace reports cumulative counters at the start of queries one and 5,000.
Diagnostic instrumentation changes timing. Use the original binary for qualification.

Run these commands after preparing the pinned runner. Choose an empty output directory.

```sh
out=target/vector-trace
mkdir "$out"
runner=target/delivery/vector-runner
target/debug/prpl build --emit-c examples/vector_db/server/mini_qdrant_server.prpl -o "$out/server.c"
python3 -B benchmarks/vector_db/instrument.py "$out/server.c" "$out/observed.c"
gcc -O3 -march=native -std=c11 -I benchmarks/vector_db "$out/observed.c" -lm -pthread -o "$out/observed"
OPENBLAS_NUM_THREADS=2 "$runner/.venv/bin/python" -B -u benchmarks/vector_db/prefix_gate.py "$out/observed" "$runner" "$out/stages.jsonl"
```
