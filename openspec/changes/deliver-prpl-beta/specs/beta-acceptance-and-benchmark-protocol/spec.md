## ADDED Requirements

### Requirement: Executable 65-case Beta Acceptance Suite (`B01a`–`B23a`) and Surface Inventory Reconciliation (`Gap 18`)
Before cutting `v1.0.0-beta.1`, the project SHALL execute and archive machine-readable receipts for all 23 acceptance families (`B01a`–`B23a`, 65 cases defined in `openspec/changes/deliver-prpl-beta/review/acceptance-suite.md`) against the single installed release candidate binary identified by SHA-256:
- Refresh and reconcile the complete surface inventory (all CLI commands, decorators, imports, builtins, module members, and core members; 295+ entries) with zero unexplained missing, duplicated, or undocumented entries.
- Preserve separate positive, negative-control, and recovery receipts per case, engine, and target (never filling two engine cells from one run).
- Enforce coverage and mutation floors: frontend/checker/PIR `>= 85%` lines and `>= 80%` branches; critical Rust & Mull mutation floors `>= 80%`; HTTP/HTTPS service example `100%` mutation score; zero-eligible-mutant sets cannot pass.
- Enforce the **zero-averaging release rule**: any failed or missing mandatory row keeps `v1.0.0-beta.1` open; blocked hardware/lab runs stay explicitly `BLOCKED` and never pass silently.

#### Scenario: Candidate release manifest validates all 65 acceptance cases with zero missing mandatory rows (`B23a`)
- **WHEN** the integrated beta qualification runner generates the single-candidate evidence ledger across `B01a`–`B23a`
- **THEN** every mandatory case records candidate revision, binary SHA-256, selected vs observed engine/allocator, expected vs observed exit/stdout/stderr/side-effects, positive/negative/recovery status, and zero failed or unmeasured mandatory rows remain before tagging `v1.0.0-beta.1`.

### Requirement: Noise-calibrated performance regression policy (`Gap 14`, `Gap 28`)
Benchmark qualification SHALL establish host measurement noise using ten paired baseline repetitions per host class. For elapsed time (reversed for throughput), any candidate-to-baseline median change worse than `max(5%, 2 * median_absolute_baseline_pct_change)` SHALL trigger an investigation and a fresh full comparison on the same machine before release. A second host MAY help diagnose variation but SHALL NOT be a prerequisite for development, push or release. Hard budget violations (such as the 14 MiB scanner node cap, unbounded RSS/page slope, or correctness failures) SHALL fail the gate regardless of speed improvements.

#### Scenario: Paired baseline noise check gates performance publication (`B04a`, `B21a`, `B21b`)
- **WHEN** performance benchmarks run on a candidate release across 10 paired repetitions
- **THEN** timings are published ONLY for oracle-verified matching outputs, host noise thresholds are recorded alongside medians and tails, and any unbounded memory slope or correctness error fails the gate immediately.

#### Scenario: Local HTTP recovery after a failed comparison
- **WHEN** an investigation retains the failed result and repeats the full workload on the same machine with matching binary hashes
- **THEN** fresh trials and a fresh capped run meeting the original and reviewed limits SHALL satisfy the HTTP comparison without another host. Missing samples, copied trials, a reused capped run or a failing result SHALL block delivery.

### Requirement: Enforce regression checks throughout alpha delivery
Every source push and release SHALL run the same compatibility and performance checks. Every confirmed bug SHALL have a fix and a regression test. Failed or missing checks SHALL block delivery. Preserve the frozen fixtures, performance samples, limits, and previous release identities.

#### Scenario: An alpha candidate changes an existing behavior
- **WHEN** a candidate rejects a previously valid example, produces incorrect output, misses a hard budget, or falls below a required test floor
- **THEN** the local push and release paths stop until a reproducing test, fix, and clean verification establish recovery.

### Requirement: Qualify vector search independently of the editor demo
The PRPL workspace SHALL expose executable vector search examples and independently checked benchmark inputs.
Compatibility requires the collection, point, search, query, filter and index contracts in A5-168 through A5-185.
A local fixture SHALL NOT qualify a production deployment or an upstream comparison.

#### Scenario: Compare two servers
- **WHEN** running the pinned benchmark against PRPL and Qdrant
- **THEN** use separate disposable stores, identical REST transports, datasets, settings and resource limits.
- **AND** reject missing samples, unverified rankings, unsupported hardware or incomplete recovery and soak evidence.

### Requirement: Qualify production vector deployments in order

Delivery SHALL require all three production gates before claiming readiness. Small regression fixtures SHALL NOT qualify a production deployment.

#### Scenario: Concurrent snapshots

- **WHEN** 16 and 100 clients search during updates
- **THEN** readers overlap, see consistent versions and scale across cores
- **AND** 1,000 searches cause fewer than 50 combined mmap and munmap calls
- **AND** ten 25.5 MiB uploads stay below 45 MiB RSS with less than 5% retained drift

#### Scenario: Recover acknowledged mutations

- **WHEN** the official client tests collection lifecycle, both upsert formats, indexes, filters, both query routes and point deletion
- **THEN** packed SQ8 traversal and exact reranking respect the filter and cardinality plan
- **AND** SIGKILL recovery preserves every acknowledged durable mutation with perfect Recall@10 and no logged credentials

#### Scenario: Compare production workloads

- **WHEN** the unchanged runner compares both engines on the same host
- **THEN** record DBpedia 100K results at both recall targets and concurrency levels from A5-215
- **AND** enforce A5-216 through A5-219 for selectivity, memory, scale and latency

#### Scenario: Distribute verified examples

- **WHEN** assembling release assets
- **THEN** validate the candidate against the pinned runner and reject missing or stale evidence
- **AND** verify the offline source package, IDE, documentation, interactive HNSW trace and downloadable video

### Requirement: Production data recovery and full language gauntlet
The delivery process SHALL enforce A5-244 through A5-286 in order and retain measured evidence for the clean revision.

#### Scenario: Serve concurrent authenticated reads and durable changes
- **WHEN** readers retrieve, scroll, count or search during point and payload updates
- **THEN** every response observes a consistent snapshot and all acknowledged changes survive restart
- **AND** credentials stay out of output and logs

#### Scenario: Restore a verified snapshot
- **WHEN** an operator restores a collection or starts an empty node from a full backup
- **THEN** check all records and indexes against the snapshot and reject corruption without changing live data

#### Scenario: Exercise every language suite
- **WHEN** the unified runner executes vector_db, gateway, redis_lite, etl_1brc and wasm_edge
- **THEN** enforce all numeric and correctness gates with live memory samples
- **AND** stop on missing evidence, unsupported behavior or any failed check

### Requirement: Asynchronous write visibility
The server SHALL distinguish committed points from indexed points. Search MUST include pending points while construction continues.

#### Scenario: An import overlaps queries
- **WHEN** a caller appends points with `wait=false`
- **THEN** it can retrieve those points after acknowledgement
- **AND** the collection reports pending indexing until its graph contains every active point
- **AND** each background update has a separate memory scope and publishes a consistent graph
- **AND** a failed callback stops service before it can incorrectly report success

### Requirement: Exclusive storage ownership
The database SHALL hold an exclusive directory lock before replay, recovery cleanup or cold restore.
The lock SHALL cover the server lifetime and protect the directory across native and VM processes.

#### Scenario: Another writer owns the same directory
- **WHEN** another server starts on a different port with the same storage directory
- **THEN** startup fails before writing any file or accepting requests
- **AND** killing the owner allows a new server to recover all acknowledged writes

### Requirement: Benchmark dataset identity
The qualifier SHALL verify each required dataset before starting the first import and again before sealing evidence.

#### Scenario: An upstream registry entry changes
- **WHEN** a dataset definition is duplicated, redirected or uses a different metric
- **THEN** qualification fails before either engine starts
- **AND** changed vector or ground truth files invalidate the run

### Requirement: Safe filter selection
The database SHALL reject unsupported predicates and mismatched field types before evaluating a selection.

#### Scenario: An invalid exclusion would select protected rows
- **WHEN** a caller supplies a malformed must_not condition to a read or a write
- **THEN** the server returns HTTP 400 and preserves every point, payload and index

### Requirement: Bounded scratch retention
Only an admitted reader SHALL expand an HTTP worker's reusable query cache beyond the normal arena allowance.
A writer MAY reuse existing pages. Large uploads SHALL release used pages during rewind.

#### Scenario: Growing snapshots overlap searches
- **WHEN** workers alternate small requests with writes that scan an expanding journal
- **THEN** writes cannot expand the warmed query cache
- **AND** 1,000 warm searches use fewer than 50 mappings and unmaps combined
- **AND** retained memory increases by at most 5% during the mixed soak

### Requirement: Reachable base layer
Every inserted vector SHALL retain a path from any HNSW entry through the base layer.
The graph MUST respect the configured degree and use actual similarity scores.

#### Scenario: An outlier follows identical vectors
- **WHEN** a new vector ranks below every neighbor of its nearest cluster
- **THEN** reverse pruning preserves a reciprocal path to the outlier
- **AND** a full-width graph search agrees with exact ranking before and after a replacement
