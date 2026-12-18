# Specification: Memory And Execution Runtime

## Purpose

Define how runtimes manage memory and execute concurrent programs.

## Requirements

### Requirement: Three-tier zero-GC region and scope memory runtime
The runtime SHALL manage values across three tiers—machine stack, task-owned regions with lexically nested scopes, and explicit manual/pinned memory (`std/pool`, `@pin`, C FFI)—with zero garbage collection (`R-GEN-2`, `S-MEM-1..8`). Ending a scope SHALL free its memory in O(1) time; returning or yielding a value SHALL place it directly in the destination scope or move its pages without copying (`S-MEM-6`).

#### Scenario: Scope exit frees all scope allocations in one step
- **WHEN** a block or sequential loop iteration ends
- **THEN** its scope pointer resets in O(1) time without per-object traversal, while returned values survive in the caller's scope

#### Scenario: Cross-package value sharing without conversion
- **WHEN** package A (configured with `tree`) passes a value to package B (configured with `slab`) via `[memory.packages]` (`S-SET-3`, `S-MEM-12`)
- **THEN** both packages read the value through the unified 32-bit (or `pointer_bits = 64`) slot-offset format and shared owner table with zero serialization or copying

### Requirement: Tree, slab, and auto backends with SIMD-probed control bytes and CLOCK spill
The runtime SHALL implement `tree`, `slab`, and `auto` backends (`S-MEM-9..13`) controlled solely by application `cluster.toml` or `--memory` (`S-SET-2`). The slab allocator SHALL track slot states (`EMPTY`, `LIVE`, `PINNED`, `SPILLED`) with a 7-bit owner hash and reference bit in a SIMD-scanned control-byte array (`R-MEM-9`). Under disk-spill mode (`spill = "disk"`), the runtime SHALL evict warm whole paused-task regions and whole old blackboard version pages (`T-R` for `tree`, `S-R` for `slab`, requiring zero internal pointer fixup) in CLOCK approximate-LRU order and reload transparently on touch (`R-MEM-10`), while running incremental compaction within configurable p99/p99.9 pause budgets (`R-MEM-12`).

#### Scenario: Program exceeding RAM budget succeeds under disk spill
- **WHEN** a program configured with `spill = "disk"` allocates paused tasks or old blackboard versions exceeding `[memory] budget`
- **THEN** warm data spills to disk and reloads on touch, producing byte-for-byte identical output to an unconstrained run while meeting compaction p99.9 pause budgets

#### Scenario: Pinned and running task memory never spills
- **WHEN** memory pressure triggers eviction while a `@pin` C/GPU buffer or active running task is live
- **THEN** pinned and active-task regions remain resident and are never relocated or evicted

### Requirement: Runtime enforcement of per-package memory policies, isolation, and accounting
The runtime owner table SHALL store each region's owning package ID, active backend (`tree`, `slab`, `fixed_slab`), `spill_policy` flag (`ALLOW`, `NO_SPILL`, `PIN_ONLY`), and isolation mode (`SHARED_OWNER_TABLE` or `ISOLATED_ARENA`). Regions belonging to a package with `spill_policy = "forbid"` SHALL never be selected by CLOCK eviction and SHALL be securely wiped (volatile zero-fill) upon O(1) scope exit. Packages requesting `isolation = "isolated_arena"` SHALL allocate from a dedicated package-private pool with explicit ownership transfer or validated copy at package boundaries. `prpl profile --by-package` and OpenTelemetry memory metrics SHALL report peak bytes, active backend, and spill events segmented by package.

#### Scenario: Isolated-arena package stays memory-partitioned and attributable
- **WHEN** an untrusted parser package declares `isolation = "isolated_arena"` and processes external data inside an application using `slab`
- **THEN** its allocations are confined to its dedicated arena, freed independently on scope exit, and reported separately under `prpl profile --by-package`

#### Scenario: No-spill package wipes sensitive pages on scope exit
- **WHEN** a function in a `spill_policy = "forbid"` package exits its lexical scope
- **THEN** the runtime skips the region during disk-spill sweeps and zeroes the freed scope bytes before returning them to the free list

### Requirement: Zero-storage mode, memory boundaries, ring queues, and typed blackboards
In zero-storage mode (`spill = "none"` with mandatory `budget`), the runtime SHALL never write memory to disk (`S-MEM-17`). `mem.limit(bytes, f)` SHALL establish an accountable memory boundary returning `T or MemoryError` (`S-MEM-18`, `S-MEM-19`), unwinding `defer` statements and freeing boundary memory in one step upon `MemoryError.Full(needed, limit)`. An allocation exceeding budget outside all boundaries SHALL fault with `F008` (`S-MEM-21`). The runtime SHALL also provide fixed-slot `Ring<T>` (`std/queue`, `S-MEM-22`) with flat memory after initial fill and versioned MVCC `Board<T>` (`std/board`, `S-MEM-14..16`) with single-flight `get_or_make` and highest-round-wins deterministic writes in `cap` loops.

#### Scenario: Exceeding mem.limit returns typed MemoryError and runs defers
- **WHEN** work inside `mem.limit(1_000_000, f)` attempts an allocation exceeding the limit or global budget
- **THEN** all `defer` handlers inside the boundary execute in reverse order, the boundary region is freed in O(1), and `MemoryError.Full(needed, limit)` is returned to the caller

#### Scenario: Ring queue memory stays flat across one million pushes
- **WHEN** a loop pushes 1,000,000 fixed-size records into `queue.ring(100)`
- **THEN** memory accounting charges only the initial 100 slots and remains flat thereafter

### Requirement: Stackless coroutine trampoline and deterministic structured scheduler
Functions capable of waiting SHALL execute as stackless state machines scheduled on worker-thread trampolines, while non-waiting functions SHALL execute directly on the native machine stack (`S-EXE-1..3`). `extern fn` C calls SHALL execute on a borrowed OS thread stack without suspending tasks (`S-EXE-4`). The scheduler SHALL support `work_stealing` and `pinned` (`i mod n`) modes with `cores` configured in `cluster.toml` (`S-SET-5`), structured `cap` loop join/cancellation (`S-CON-3`, `S-CON-6`), input-ordered `yield` streams (`S-CON-7`), and fixed 4,096-item binary-tree float reductions (`S-CON-9`).

#### Scenario: Output invariance across scheduler modes and core counts
- **WHEN** a program with `cap` loops, blackboard writes, and `float` stream `sum`/`mean` runs under `work_stealing` (1, 4, 16 cores) and `pinned` (4 cores)
- **THEN** all runs produce identical outputs bit for bit (`S-PER-3`)

#### Scenario: Unhandled round error cancels unstarted rounds and unwinds defers
- **WHEN** one round of a `for x in items cap 8` loop returns an unhandled error or faults
- **THEN** unstarted rounds are cancelled, started rounds complete their `defer` blocks, and the loop propagates the error deterministically

### Requirement: Portable bit-identical floating-point math and guarded Sync recursion
The runtime (`libprpl_rt`) SHALL link a pure-MIT portable IEEE 754 math core (correctly rounded `sqrt` and `pow`/`^`) so floating-point results never drift across glibc, musl, macOS, Windows, or WASM (`S-PER-3`), SHALL canonicalize `NaN` payloads and provide total-order `sort` for floats, and SHALL enforce a deterministic stack-depth guard on `Sync` recursive functions so exhausting stack inside `mem.limit` returns `MemoryError.Full` (or faults with `F008` outside boundaries) instead of an unguarded segfault.

#### Scenario: Cross-OS float math produces bit-identical results
- **WHEN** a PRPL program computes `sqrt`, `^`, and `sort` over floats including `-0.0` and `NaN` on Linux, macOS, Windows, and WASM
- **THEN** all targets print identical outputs bit for bit

#### Scenario: Deep Sync recursion inside mem.limit returns MemoryError instead of segfaulting
- **WHEN** a non-waiting recursive function exceeds its stack guard inside `mem.limit(bytes, f)`
- **THEN** the runtime unwinds `defer` handlers cleanly and returns `MemoryError.Full` rather than crashing the process

### Requirement: OS-level capability sandboxing and rootless container enforcement
On supported OS targets (Linux via seccomp-bpf + Landlock; WASI via capability imports), compiled binaries SHALL enforce the package capability manifest (`net`, `fs`, `exec`, `ffi`, `gpu`) at the OS boundary (`R-BLD-4`, `S-PKG-26..28`), preventing unauthorized syscalls even from linked C libraries or FFI code.

#### Scenario: Binary without net capability blocked by OS sandbox
- **WHEN** a compiled Linux binary whose `pkg.toml` omits `net = true` attempts to open a network socket (even via `extern fn`)
- **THEN** the kernel rejects the syscall under seccomp/Landlock enforcement

### Requirement: Built-in hardware-speed OpenTelemetry observability
Both the compiler and compiled PRPL binaries SHALL emit OpenTelemetry spans and metrics (`R-OBS-1..4`, `S-SET-6..7`) engineered for minimal hardware overhead:
- When `[telemetry] mode = "off"` (the default), instrumentation probes SHALL be dead-code-eliminated in PIR/LLVM so zero instructions execute on the hot path (`0 ns` overhead).
- When `mode = "file"` or `mode = "stream"`, span names and static attribute keys SHALL be interned to integer IDs at compile time, timestamps SHALL use calibrated hardware cycle counters (`RDTSC` / `CNTVCT_EL0`), and tasks SHALL write fixed-size records into thread-local lock-free SPSC ring buffers drained off the critical path by a background binary OTLP/Protobuf batcher (dropping with an atomic counter if full, never blocking worker tasks).
- Trace context and embedded `service.version` SHALL propagate automatically across `cap` tasks, `mem.limit` boundaries, and `@stage` transports; custom `@span("name")` decorators and user exporters SHALL be supported.

#### Scenario: Telemetry off incurs zero measurable overhead
- **WHEN** a benchmark binary compiles with `[telemetry] mode = "off"`
- **THEN** probe points are eliminated at compile time and hot-loop assembly contains zero telemetry instructions

#### Scenario: Streaming telemetry stays lock-free and non-blocking under saturation
- **WHEN** a high-throughput `cap` workload runs with `[telemetry] mode = "stream"` and an unreachable or slow OTLP collector
- **THEN** worker tasks never block on telemetry I/O, dropped spans are counted atomically, and program output and latency budgets remain intact

### Requirement: Distributed cluster stages, transport selection, and task checkpoint/migration
Functions decorated with `@stage("name")` SHALL deploy to topology-configured nodes in `cluster.toml` (`S-EXE-6`, `S-L3-7`), automatically adding `NodeError` to cross-stage call return types. The transport layer SHALL negotiate shared memory, GPU interconnects, RDMA, then TCP/QUIC in priority order (`S-L3-8`). Paused tasks—represented as closed values containing state ID, region pages, and hashes of frozen parent data—SHALL support `@checkpoint` persistence, `prpl resume`, and live migration across nodes (`S-EXE-5`, `R-DST-2`).

#### Scenario: Node loss produces typed NodeError without crashing cluster
- **WHEN** a three-node cluster loses a worker node mid-stage call
- **THEN** callers receive a typed `NodeError` and checkpointed tasks resume cleanly on surviving nodes with identical final output


### Requirement: Linked C11 runtime with O(1) scoped arena reclamation, streaming I/O, and zero-DOM JSON projection
Compiled binaries produced by `prpl build` and `prpl run` SHALL link and execute the verified C11 runtime (eliminating the leaking `g_prpl_allocs` linked list):
- **O(1) scoped scratch arena reclamation:** Loop and stream iterations SHALL save and rewind 64 KiB `_Alignas(16)` arena pages (`prpl_arena_save` / `prpl_arena_rewind`) in O(1) time while promoting surviving values cleanly, keeping resident memory flat across unbounded streams.
- **Streaming file & JSON primitives:** The runtime and VM SHALL provide streaming `read_lines(path)` and `read_chunks(path, chunk_bytes)` returning lazy streams backed by fixed reusable buffers, single-pass zero-DOM schema projection (`line as RecordType`) that skips unreferenced JSON keys without DOM allocation, `mem.rss_bytes()`, and monotonic/realtime `now_ns()`/`now_ms()`.
- **Enforced per-package memory & OS sandbox policies:** `cluster.toml` `[memory]` (`tree`/`slab`/`fixed_slab`), `spill_policy = "forbid"` (per-slot check + volatile zero-wipe + `mlock`/`MADV_DONTDUMP`/`PR_SET_DUMPABLE=0`), `isolated_arena`, multithreaded `cap` scheduling, and Linux Landlock + seccomp-bpf (with mandatory `AUDIT_ARCH` verification, fail-closed init, and capability-driven `--allow-net` for `@stage` containers) SHALL be enforced in compiled binaries.

#### Scenario: 1 GB NDJSON scan completes under 14 MB kernel-enforced RSS cap
- **WHEN** a compiled PRPL binary streams a 1.00 GiB NDJSON file using `read_lines` / `read_chunks` and `line as LogEvent` inside `docker run --memory=14m --memory-swap=14m`
- **THEN** the binary completes with exit code 0, peak RSS ≤ 14 MB, zero OOM kills, and output bit-identical to `/usr/bin/jq`

#### Scenario: Seccomp filter rejects 32-bit compatibility syscall bypass
- **WHEN** a compiled Linux binary with `[capabilities] net = false` executes under seccomp-bpf and attempts an unauthorized syscall via alternate ABI architecture or `io_uring_setup`/`socketpair`
- **THEN** the BPF filter verifies `AUDIT_ARCH` first and terminates/rejects the syscall without failing open

### Requirement: End-to-end native OpenTelemetry instrumentation and real multi-container streaming `@stage`
Compiled PRPL binaries and CLI tools SHALL provide real, end-to-end observability and distributed stage execution:
- **End-to-end OTel (`@span`, `--otel`, `cluster.toml` `[otel]`):** `@span("name")` SHALL lower cleanly in PIR, C11, and VM; `prpl run`, `prpl build`, and `prpl profile` SHALL honor `--otel [off|file|stream]`, `--otel-out <path>`, `cluster.toml` `[telemetry]`/`[otel]`, and W3C `TRACEPARENT`, emitting OTLP JSON spans containing 128-bit `trace_id`, 64-bit `span_id`/`parent_span_id`, real monotonic/wall-clock timestamps, `node_id`, `transport`, `bytes_in`, `matches`, `rss_bytes`, `rss_peak_bytes`, and `arena_resets` via incremental ring flushing (never truncating or blowing RAM).
- **Real native multi-container `@stage` streaming:** `prpl_cluster.c` and native `@stage` codegen SHALL resolve real `host:port` endpoints via `getaddrinfo`, stream 256 KiB line-aligned chunks over persistent authenticated TCP connections carrying W3C `traceparent`, support `--serve-stage <name> --listen <host:port>` worker mode in the compiled PRPL binary itself (no Python wrapper), validate `fstat` sizes before `mmap` in SHM transport, and authenticate `@checkpoint` / `prpl resume` payloads over all fields without source-string code injection.

#### Scenario: Two-container distributed 1 GB scan stays under 14 MB per container with unified OTel trace
- **WHEN** a compiled PRPL coordinator streams a 1.00 GiB NDJSON file across two rootless `FROM scratch` PRPL worker containers each capped at `mem_limit: 14m` / `memswap_limit: 14m`
- **THEN** both containers complete with peak RSS ≤ 14 MB, final output is bit-identical to local PRPL and `/usr/bin/jq`, and captured OTLP JSON traces share a single unified `trace_id` with parent→child spans across container boundaries
