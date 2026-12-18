## ADDED Requirements

### Requirement: End-to-end memory backend & spill contract enforcement and observed `prpl profile` (`Gap 29`)
`prpl-cli` (`commands_core.rs`, `commands_pkg_ops.rs`) and `prpl-pkg::contracts` SHALL resolve package and `cluster.toml` memory backend/spill contracts consistently across ALL commands (`check`, `run --vm`, `build`, `run`, `test`, `publish`, `profile`):
- Unsupported backends (`fixed_slab` when `pkg.toml` allows `["tree", "slab"]`) and forbidden spill (`spill = "disk"` vs `spill = "forbid"`) MUST fail with `E049` everywhere.
- Invalid backend names (`"tre"`) and missing required budgets (`spill = "none"` without `budget`) MUST fail with `E045` everywhere, including `prpl profile`.
- Distinct `cluster.toml` backend configurations MUST compile into distinct binaries invoking the actual requested allocator and enforcing configured hard memory budgets at runtime.
- `prpl profile` MUST report actual observed runtime owner events and peak bytes (never simulated allocator counts or succeeding on invalid syntax/contracts), explicitly distinguishing any static upper-bound estimate from observed execution.

#### Scenario: All nine memory configurations enforced across six commands (`B07a`, `B12g`)
- **WHEN** the nine memory configurations (`tree`, `slab`, `auto`, `fixed_slab`, `unsupported`, `disk`, `tiny`, `typo`, `missing`) run across `check`, `run --vm`, `build`, `run`, `profile --by-package`, and `profile --slots`
- **THEN** valid configurations produce distinct backend binaries returning `2870`, `unsupported`/`disk` reject with `E049` on all six commands, `typo`/`missing` reject with `E045` on all six commands, `tiny` enforces its 1 KiB ceiling at runtime, and `profile` matches observed owner events.

### Requirement: Budget-strict slab reload pre-reservation (`Gap 30`)
`runtime/c11/prpl_slab.c` SHALL reserve live budget headroom by evicting cold non-pinned regions **before** reloading a paused region so live memory never doubles past the configured budget (`256 → 512` bytes), returning a typed `MemoryError` without partial state if headroom cannot be reclaimed. All compiler warnings (including ignored `ftruncate` return value at `prpl_slab.c#L406`) SHALL be eliminated.

#### Scenario: Slab reload respects 256-byte budget across 100,000 pressure events (`B07d`)
- **WHEN** alternating hot/cold paused regions reload under a 256-byte budget across `>= 100,000` pressure events (with pinned, active, no-file, and no-spill negative controls)
- **THEN** live bytes NEVER exceed 256 bytes during reload, restored payloads match unconstrained bytes exactly, pinned regions remain protected, and eviction order, disk bytes, p99/p99.9 pause, and RSS are recorded.

### Requirement: Bounded tree allocator page reuse across resets (`Gap 31`)
`runtime/c11/prpl_tree.c` SHALL cap and reuse or release freed arena pages on scope/batch reset so repeated identical batches plateau in retained pages after warm-up (eliminating the 4 → 61 linear page growth) with bounded reset cost separated from adoption and secure wiping.

#### Scenario: 10,000 equal tree batches maintain bounded retained pages (`B07c`, `B07e`)
- **WHEN** identical tree allocation batches run for 10,000 consecutive resets alongside nested adoption, returns, and protected-byte wipes
- **THEN** retained page count plateaus after warm-up (near-zero page slope), live memory does not accumulate, and wipe verification confirms zero leaked protected bytes.

### Requirement: Pre-allocation `mem.limit`, general `for ... cap N` concurrency, and OTLP tracing (`Gap 11`)
1. `mem.limit(...)` SHALL charge allocation budgets **before** calling OS/heap allocators in both native C11 (`rt_ops.c`) and `prpl-vm`, preventing 8×–24× native RSS overruns and 113 MiB VM traps.
2. `for ... cap N` SHALL support general loop bodies on a real bounded worker pool with deterministic input-order output, measured simultaneous worker overlap respecting `cap`, immediate cancellation of pending work on error, and bounded result memory.
3. OpenTelemetry export SHALL emit valid OTLP `ExportTraceServiceRequest` camelCase JSON (`resourceSpans`, `scopeSpans`, `traceId`, `spanId`, `parentSpanId`, `startTimeUnixNano`) over buffered non-blocking transport with explicit dropped-span counters, verified against a live OTLP collector.

#### Scenario: Pre-alloc `mem.limit`, barrier-timed `cap N` overlap, and live OTLP ingestion (`B07a`, `B08a`, `B08b`, `B09c`)
- **WHEN** a program hits `mem.limit(1<MB>)`, runs barrier-synchronized `cap 1/2/4/8` tasks with delayed earliest items and an injected failure, and exports traces to a slow/disconnecting live OTLP receiver
- **THEN** `mem.limit` traps cleanly near the configured limit with recoverable `MemoryError`, simultaneous workers respect `cap` while preserving input order and cancelling pending tasks on error, and an independent OTLP parser validates every exported span and drop count without stalling application execution.

### Requirement: Non-silent file I/O and distributed `@stage` failure propagation (`Gap 27`)
Missing input files (`read_lines`/`read_chunks`) and unavailable or midstream-failed `@stage` workers SHALL NEVER return exit `0` with empty/zero totals. Distributed stages SHALL enforce configurable RPC deadlines, surface typed `StageError` / non-zero exit on incomplete work, and support idempotent durable checkpoint resume across local, 2-container, and 3-node topologies without lost or duplicate IDs.

#### Scenario: Missing file and unreachable `@stage` worker fail fast within deadline (`B09a`, `B09b`)
- **WHEN** the scanner runs against a nonexistent path, a TCP `@stage` with no listening worker, a midstream worker kill before checkpoint acknowledgement, and a real empty file
- **THEN** only the real empty file exits `0` with zero rows; missing input and dead workers fail non-zero within the configured deadline instead of returning empty success after 177 s, and resuming a durable checkpoint twice produces exact deduplicated ledger totals.

### Requirement: Select storage by ownership and reuse
Native C11 and the reference VM SHALL preserve Board semantics under explicit storage policies.
The options record selects storage, as in `board.open({ storage: "cow" })`.
Both `board.open()` and `board.open("name")` SHALL preserve existing programs. Unknown policies SHALL fail explicitly.
Numeric scratch buffers SHALL avoid hashing and shared ownership in exclusive mode.
Shared blocks SHALL detach only on mutation. Deduplication SHALL compare contents before reusing a handle.
All modes SHALL respect nested memory budgets, rollback and handle lifetimes.

#### Scenario: Reusing a block after rollback
- **WHEN** a child changes a value and its parent exceeds the allocation budget
- **THEN** the original value and all existing views survive unchanged
- **AND** later successful writes and deletions reclaim unreferenced blocks

#### Scenario: Concurrent segment publication
- **WHEN** independent segment workers build neighborhoods concurrently
- **THEN** readers see complete published versions and failed jobs leave no partial edges
- **AND** durable acknowledgments follow persistence and survive interruption

#### Scenario: Qualification order
- **WHEN** the 10K prefix misses its four-second deadline, recall, CPU, throughput or accuracy requirement
- **THEN** the same-host 100K comparison SHALL remain blocked
