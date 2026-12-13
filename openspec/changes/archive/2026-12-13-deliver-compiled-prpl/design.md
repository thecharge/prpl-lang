## Context

### 1. Evaluation of the Prototype VM (`prototype/PRPL-Draft-6-E2E-v7/PRPL/`)

An empirical audit of the prototype establishes a remarkably complete specification and working proof-of-concept interpreter, alongside clear engineering gaps that prevent it from serving as a real systems language:

| Dimension | Prototype State | Verified Findings & Gaps |
|---|---|---|
| **Specification & Grammar** | 262 normative rules (`SPEC.md`), 111 core + 23 backlog requirements (`REQUIREMENTS.md`), `prpl.gbnf`, 27 keywords, 3 levels | High maturity. Two grammar engines (`prpl_conformance.py`, `llguidance`) and plain-English <=20-word checks pass. |
| **Reference VM (`vm/prplvm/`)** | 21 Python modules (~11,550 LOC total with tests) | Tree-walking interpreter only. Single-threaded simulated `cap` clock; memory runtime only counts bytes. |
| **Conformance & Environment** | 167 conformance cases + 40 VM tests + 2 test-generated books | Live run on host without pip extras: 163/167 pass (`ver_prove*.prpl` fail because `z3-solver` is not bundled; `e2e_app`/`e2e_mutate` are sensitive to host Python subprocess setup). Proves the need for a single static binary. |
| **Unimplemented Normative Rules (12)** | Explicitly marked `specified, not in VM` in `TRACEABILITY.md` | `S-TYP-26` (zero-extra-alloc `as`), `S-TYP-31` (zero-cost units), `S-PKG-19/20` (private registries & SemVer `publish`), `S-MEM-8/13` (manual pools & 32/64-bit slot pointers), `S-EXE-1/2/4/5` (stackless state machines, trampoline, borrowed C stack, task disk checkpointing), `S-L3-8/9` (multi-tier cluster transport & zero-overhead `extern fn`). |
| **Backlog Requirements (23)** | Listed in `REQUIREMENTS.md` & `BACKLOG.md` | Native/WASM/embedded/container targets (`R-BLD-1..4`), SIMD/optimizer/JIT/reproducible builds (`R-BLD-5..8`), slab control bytes & CLOCK cold spill (`R-MEM-9..10`), distributed sim & migration (`R-DST-2..3`), full OTel/flamegraphs (`R-OBS-1/3/4`), probes/fuzzing (`R-TST-7..8`), full LSP/grammars/man pages/`prpl sig`/WASM playground/Python+Arrow (`R-TOOL-8..13`). |
| **Quality & Mutation Gates** | `ruff`, `bandit`, `vulture`, `coverage` (88%), custom `quality/mutate_vm.py` | Custom 183-line AST mutation script samples only 40–60 sites (60.0% VM / 73.3% typechecker killed). Not industry-standard, slow, and unsynchronized with PR diffs. |
| **Formal Proofs** | `proofs/prpl_proofs.py` — 54 Z3 lemmas + 5 negative controls | Covers expression-only PRPL Core (12 constructors). Trusts hand-written Python induction & Z3 encoding rather than a small proof kernel (Lean 4). No verification of compiler passes or unsafe runtime code. |
| **IDE & Playground** | Docker Compose stack (`ide/vm-api`, `ide/web`, Monaco, `prpl lsp`) | Runs real VM in hardened container (uid 10001, read-only FS, no net); LSP lacks rename & formatting; browser playground requires server container rather than client-side WASM. |

### 2. Articulated Purpose of PRPL

PRPL is designed as a **unified, deterministic, compliance-by-construction compiled systems language** guided by *"Intuition follows form. Form follows function."* It resolves three chronic trade-offs in modern software engineering:

1. **Ergonomics vs. Systems Control (`R-PER-1`)**: Developers write Python/TypeScript-grade readable code (27 keywords, one loop `for`, one branch `if`/`is`, one declaration `let`/`let mut`, zero `async`/`await` coloring) while compiling down to zero-GC region/slab memory, flat C-compatible structs, and native/embedded/GPU binaries. Progressive levels (Level 1 Script → Level 2 App → Level 3 System) let learners become productive in 15 minutes and ship real programs in 2 hours without premature systems complexity.
2. **Human & AI-Model Co-Legibility (`R-PER-2`)**: Unlike languages with sprawling syntax and implicit coercions that cause small LLMs to hallucinate, PRPL enforces one canonical form (`prpl fmt`), a normative GBNF grammar for constrained decoding (`prpl.gbnf`), compact context surfaces (`llms.txt` <4k tokens, `prpl sig` <2k tokens), and deterministic JSON diagnostics with automated patches (`prpl check --json`, `prpl fix`)—enabling 1B-class models to generate verified, production-grade code.
3. **Deterministic, Auditable, Secure Compute (`R-PER-3`)**: Scientific, data, and critical infrastructure workloads demand repeatable results from laptop to cluster (`S-PER-3`: invariant under `cap`, core count, scheduler mode, and memory backend), built-in security (persistent taint tracking across `as` validators, compile-time capability manifests enforced at the OS boundary, secret/weak-crypto bans), built-in observability (zero-cost-when-off OpenTelemetry), and built-in formal verification (`prove` blocks lowered to bit-precise SMT).

---

## Goals / Non-Goals

**Goals:**
- Deliver a production, single-binary, statically linked `prpl` compiler, runtime, and toolchain achieving **100% compliance** with all 262 normative rules in `SPEC.md`, all 111 core requirements, and all 23 backlog requirements in `REQUIREMENTS.md`.
- Maintain **byte-for-byte semantic equivalence** against the frozen P0 VM oracle across all backends (C11 native, embedded, Cranelift JIT, LLVM SIMD/WASM, GPU).
- Establish an industry-standard engineering delivery pipeline encompassing coding guidelines (`S-CNF-4`), zero-junk workspace hygiene, multi-tier testing (unit, integration, E2E, property, differential fuzzing), industry-standard mutation testing (`cargo-mutants`, `Mull`, `StrykerJS`, compiled `prpl mutate`), fast automated multi-layer formal verification (Dual-Solver `Z3 + cvc5` + `Carcara` Alethe proof-certificate checking, CBMC, Alive2, Quint), and defense-in-depth AppSec/supply-chain controls (Semgrep/CodeQL, ASan/UBSan/TSan/MSan, SCA, SBOM, SLSA L3, Cosign).
- Ship incrementally across seven gated delivery phases (**P1–P7**), where every phase produces a usable, verifiable release.

**Non-Goals:**
- Self-hosting the PRPL compiler in PRPL before v1.0 (bootstrap complexity would delay delivery and weaken access to mature Rust compiler/verification ecosystems; self-hosting can be evaluated post-1.0).
- Adding features outside PRPL's "one form per concept" philosophy (`S-DOC-6`: no classes, inheritance, `async`/`await`, `while`, `match`, traits, implicit numeric coercions, or wildcard imports).
- Dropping the prototype VM before the Rust Tier-0 reference interpreter reaches 100% conformance parity.

---

## Decisions

### Decision 1: Compiler Host Language, Zero-Compromise MIT License & Full-Independence Path

**Choice:**
1. **License:** PRPL (compiler, runtime `libprpl_rt`, standard library, specs, docs, and Web IDE/playground) is strictly **MIT Licensed** with **zero copyleft** anywhere in its dependency tree (enforced via `deny.toml` permissive-only SPDX allowlist; static builds link MIT `musl`). Users own 100% of their compiled PRPL binaries with zero licensing strings attached.
2. **v1.0 Compiler Host:** Implement the standalone single-binary `prpl` compiler and AIO toolchain in a **Rust Cargo workspace** (end users never install Rust, Cargo, Python, or LLVM—they install one static `prpl` executable).
3. **Runtime Independence:** Implement **`libprpl_rt`** (the runtime linked into compiled PRPL binaries) in **pure strict MIT C11**—meaning **zero Rust exists inside compiled PRPL user binaries**, keeping embedded footprints tiny and performance at hardware limits.
4. **Post-v1.0 Self-Hosting Path (Full Independence):** Every compiler boundary is an explicit, versioned, serializable contract (`prpl.gbnf` CST/AST JSON, typed PIR binary/text representation, `BackendAdapter` trait/ABI, and pure C11 `libprpl_rt` ABI). In v2.0, the Rust compiler crates can be replaced incrementally or completely by a **self-hosted PRPL compiler** (v1 `prpl` compiling v2 `prpl`) without altering the language spec, runtime ABI, conformance suite, or user binaries.

**Alternatives considered:**
- *C++20 + LLVM directly*: High memory-safety risk in the compiler itself; slower iteration on algebraic AST/IR types; weaker out-of-the-box mutation/verification tooling than Rust.
- *Go*: Garbage-collected runtime poorly matches embedded/WASM compilation of the compiler itself and lacks mature LLVM/Cranelift integration.
- *Zig*: Strong C cross-compilation (`zig cc`), but pre-1.0 churn and no mature LSP/SMT/Cranelift/mutation-testing/formal-verification ecosystem yet. Note: we still evaluate `zig cc` alongside `clang` as a bundled C11 cross-compilation driver.
- *Python (evolving the prototype)*: Unsuitable for physical-limit compile speed, single-binary distribution, native JIT embedding, and client-side WASM demo execution.

**Rationale:** Rust is the highest-leverage, zero-performance-compromise host for v1: LLVM-compiled native speed with cache-linear arena allocation and parallel compilation, `#![deny(unsafe_code)]` safety in the compiler frontend/middle-end, native `wasm32` compilation so the *exact same* frontend/Tier-0 VM/LSP/PIR→WASM compiler runs client-side in the browser demo, and unmatched assurance (`cargo-mutants`, `proptest`, `cargo-fuzz`, `cargo-audit`, `cargo-deny`), while pure C11 `libprpl_rt` keeps generated PRPL binaries 100% independent of Rust.

---

### Decision 2: Multi-Stage Compiler Architecture & Typed Region-Aware PIR

```mermaid
graph LR
    SRC[".prpl + pkg.toml + cluster.toml"] --> LEX["prpl-syntax\nLexer + Lossless CST (prpl.gbnf)"]
    LEX --> AST["prpl-ast & prpl-fmt\nCanonical Formatter + AST JSON"]
    AST --> RES["prpl-pkg & prpl-resolve\nMVS, Lockfile, Levels, Capabilities"]
    RES --> CHK["prpl-check\nTypes, Units, Shapes, Taint,\nGates, Zero-Storage Boundaries"]
    CHK --> EXP["prpl-expand\nCompile-Time @decorator Eval,\nMonomorphization, Tree Shaking"]
    EXP --> PIR["prpl-pir\nTyped SSA IR:\nRegions, Scopes, Waits, Taint, Proof Facts"]
    PIR --> OPT["prpl-opt\nInline, Escape-to-Stack, BCE,\nStream Fusion, SIMD Vectorize"]
    OPT --> FAC{"prpl-backend\nCapability Facade"}
    FAC --> B1["C11 Adapter\nNative + Embedded"]
    FAC --> B2["Cranelift Adapter\nTier-1 JIT + REPL"]
    FAC --> B3["LLVM Adapter\nTier-2 Opt + SIMD + WASM"]
    FAC --> B4["GPU Adapter\nSPIR-V / PTX"]
    FAC --> B5["SMT-LIB2 Adapter\nZ3 / cvc5 (prove)"]
    PIR --> T0["prpl-vm\nTier-0 Reference Oracle"]
```

**Key IR Design (`prpl-pir`):**
- **Explicit Regions & Scopes**: Every lexical block, loop iteration, `cap` task, and `mem.limit` boundary is an explicit region/scope handle in PIR; outward-reference invariants (`S-MEM-5`) and caller-scope return placement (`S-MEM-6`) are type-checked on PIR itself (`pir_verify` pass runs after every optimization!).
- **Effect & Suspension Coloring (`S-EXE-3`)**: A whole-program fixpoint pass tags each PIR function as `Sync` (compiled to normal machine stack) or `MayWait` (transformed into a stackless state machine with explicit suspend/resume states and live-variable frames).
- **Zero-Allocation Streaming `as` Validators (`S-TYP-26`)**: Lowered into fused single-pass state machines over byte/JSON/CSV/Arrow cursors that construct only the target struct/list directly in the destination region.
- **Erased Units & Preserved Proof Facts**: Physical units (`float<m/s>`) are erased to `f64` after type checking (`S-TYP-31`); range limits (`int(0, 150)`) and `assert` predicates are preserved as PIR value-range facts consumed by bounds-check elimination and SMT lowering.
- **Deterministic Canonical Representation**: Every symbol table, monomorphization queue, and IR emission uses `BTreeMap`/sorted deterministic ordering to guarantee reproducible builds (`R-BLD-8`).

**Language Semantics & Compiled ABI Resolutions (Zero Ambiguity):**
1. **No Silent Overrides & Order-Independent Overloads (`E054`):** Duplicate functions with identical first-parameter types in one package fail statically with `E054`. Overloaded dispatch (`S-FN-5`) picks the most-specific match independent of file order (`S-PKG-1`: exact concrete > narrower structural record > generic `T`); ambiguous ties fail with `E054`.
2. **Canonical Structural Record Layout & Width Subtyping:** Non-`@pack`/`@align` structural records sort fields by `(alignment DESC, name ASC)` for bit-identical C struct layout (`S-TYP-6`, `S-TYP-7`). Width subtyping (`{ age, name }` → `{ name }`) monomorphizes on the caller's concrete layout (zero-copy) or emits a stack-projected view at non-generic ABI boundaries. `@pack`/`@align` keep exact declared order.
3. **Recursive Types, Tagged Unions, Optionals & Closures:** Recursive record/enum cycles auto-box into 32/64-bit region slot pointers (`S-MEM-13`); `T?` over pointers uses niche `0 = null` (zero extra bytes); `A | B` lowers to `{ uint8_t tag; union { ... } }`; `fn(T): R` lowers to a 2-word fat pointer `{ fn_or_step_ptr, env_slot }`.
4. **Local `Map<K, V>`, `Set<T>`, `Buf<T>`/`ByteBuf`, Bitwise `std/bits` & UTF-8 `text`:** Adds `std/map` and `std/set` (deterministic insertion-ordered region hash tables preserving `S-PER-3`), `std/buf` (`Buf<T>` & `ByteBuf` O(1) region-allocated growable builders with zero-copy `buf.freeze` for self-hosting/parsers/encoders without `W003` O(N²) copying), complete bitwise primitives in `std/bits` (`and`/`or`/`xor`/`not`/`shl`/`shr`/`rotl`/`rotr`/`popcount`/`clz`/`ctz`), plus `std/text` and `std/json`; `len(text)`/`text(lo, hi)` count Unicode scalar values (matching the P0 Python oracle), `byte_len(text)` counts UTF-8 bytes, and structured `as` parsing uses format-tagged `read(path)` or `json.parse`/`csv.parse`.
5. **Cross-OS Bit-Identical Float Math & Guarded `Sync` Recursion:** `libprpl_rt` links a pure-MIT portable IEEE 754 math core (CORE-MATH-derived `sqrt`/`pow`), canonicalizes `NaN` bit patterns, uses total-order float `sort`, and enforces a `Sync` stack-depth guard returning `MemoryError.Full` inside `mem.limit` (or `F008` outside) instead of segfaulting.
6. **End-to-End Type Soundness (`Data`, `mut` Invariance & Generic Diagnostics):** External untyped input has opaque type `Data` and MUST pass through `as T` before use (eliminating silent `any` coercion; `any()` stays restricted to `test`/`prove` blocks per `S-CHK-8`). Immutable values/fixed refs are covariant in structural fields and refinement ranges; `mut` parameters and mutable containers (`Ring<T>`, `Board<T>`, `Map<K, V>`, `Set<T>`, `Buf<T>`) are strictly invariant (`E005`). Monomorphized generic `E002`/`E005` diagnostics print the full instantiation call stack.

---

### Decision 3: Backend Facade & Target Strategy (Phased Adapters)

Honoring `BACKLOG.md` §12.2, `prpl-backend` defines a `BackendAdapter` trait advertising a static `TargetCapabilities` struct (`threads`, `heap`, `spill`, `gpu`, `simd`, `sandbox`, `sized_floats`, `pointer_bits`).

| Adapter | Phase | Target Use Cases | Codegen / Linker Stack |
|---|---|---|---|
| **Tier-0 VM (`prpl-vm`)** | P1 | Reference oracle, simulated clock/spill/cluster, fast `prpl test` & WASM playground | Rust bytecode/PIR interpreter matching Python P0 oracle 100% |
| **C11 Adapter (`prpl-backend-c11`)** | P2 / P5 | MVP native (Linux/macOS/Windows x86-64/ARM64/RISC-V 64) + `no_std` embedded | Emits strict ISO C11 (`-std=c11 -Wall -Wextra -Werror -fno-strict-aliasing`), checked overflow via portable C11/builtin helpers trapping `F002`, deterministic `zig cc` (MIT, bundled Clang+LLD+MIT `musl`/sysroots) for single-host static cross-builds |
| **Cranelift Adapter (`prpl-backend-cranelift`)** | P6 | Tier-1 JIT, interactive REPL (`prpl repl`), sub-second dev builds | `cranelift-codegen` + `cranelift-jit` with OSR/hot-function tier-up from Tier-0 |
| **LLVM Adapter (`prpl-backend-llvm`)** | P5 / P6 | Tier-2 peak optimization (`-O3`, LTO, PGO), AVX-512/NEON/SVE SIMD (`R-BLD-5`), WASM (`wasm32-wasip2` & browser) | `inkwell` (LLVM 19/20), `wasm-opt`, verified with Alive2 translation validation |
| **Browser Live WASM Emitter (`prpl-backend-wasm-lite`)** | P4 / P5 | Client-side Web Demo live PRPL → `.wasm` compilation executed on browser native JIT (V8/SpiderMonkey/JSC) in prototype Monaco UI | Lightweight pure-Rust PIR → WASM encoder (`wasm-encoder`), zero server required, toggleable with Tier-0 VM |
| **GPU Adapter (`prpl-backend-gpu`)** | P6 | `@gpu fn` kernels (`S-L3-5..6`) | PIR -> SPIR-V (`rspirv` / `naga`) and PTX (LLVM NVPTX) |
| **SMT-LIB2 Adapter (`prpl-backend-smt`)** | P2 | `prove` blocks (`S-VER-1..5`) | Emits standard SMT-LIB2 bit-vectors (`QF_ABV` / `QF_FPBV`), solves via bundled Z3 (or external cvc5) |

**Compiler Performance Engineering ("As Fast As Physically Possible"):**
- Cache-linear flat arena allocation for CST/AST/PIR nodes (zero pointer-chasing) and global string/type interning.
- Parallel per-package frontend checking and codegen (`rayon`) plus incremental query caching so unchanged packages skip recompilation.
- Single-compile mutant schemata for `prpl mutate` and sub-100ms Cranelift Tier-1 builds for rapid dev/REPL iteration.

**Promotion Rule:** No adapter can become default until it passes 100% byte-for-byte VM-oracle parity on the full conformance suite + both books AND achieves >=80% mutation kill score on its own adapter crate.

---

### Decision 4: Real Memory, Concurrency, Sandboxing, Telemetry & Cluster Runtime (`libprpl_rt`)

```mermaid
flowchart LR
    subgraph Tiers["Three-Tier Zero-GC Memory"]
        ST["Tier 1: Machine Stack\n(Escape-Promoted Values)"]
        RG["Tier 2: Task Regions & Scopes\n(O(1) Scope Reset + Zero-Copy Move)"]
        MN["Tier 3: Manual & Pinned\n(@pin, std/pool, C / GPU Buffers)"]
    end

    subgraph Backends["Unified Owner Table (32/64-bit Slot Offsets)"]
        OT["Owner Table\npkg_id | backend | spill_policy | isolation"]
        TR["Tree Backend\n(Hierarchical Arena Pages)"]
        SL["Slab Backend\n(SIMD Control Bytes: EMPTY/LIVE/PINNED/SPILLED)"]
        ISO["Isolated Arena\n(isolation = isolated_arena)"]
    end

    subgraph Pressure["Memory Pressure Modes"]
        CLK["spill = disk\nCLOCK Eviction + Incremental Compaction\n(NO_SPILL Regions Skipped & Zero-Wiped)"]
        ZS["spill = none (Zero-Storage)\nmem.limit -> MemoryError.Full\nOutside Boundary -> Fault F008"]
    end

    RG --> OT
    MN --> OT
    OT --> TR
    OT --> SL
    OT --> ISO
    TR --> CLK
    SL --> CLK
    TR --> ZS
    SL --> ZS
```

```mermaid
stateDiagram-v2
    [*] --> Hot: Allocate in Scope
    Hot --> Warm: Unreferenced for 1 Sweep
    Warm --> Hot: Touched (Ref Bit Set)
    Warm --> Cold: Pressure (spill=disk, Allowed Region)
    Cold --> Hot: Touched (Reload from Disk)
    Hot --> Wiped: Scope Exit (spill_policy=forbid)
    Wiped --> [*]: Volatile Zero-Fill + O(1) Free
    Hot --> [*]: Scope Exit (O(1) Free)
    Pinned --> [*]: Explicit Owner Free (@pin / C / GPU)
```

```mermaid
flowchart TD
    FN["PRPL Function"] --> W{"Can Function Wait?\n(S-EXE-3 Fixpoint)"}
    W -->|"No (Sync)"| STACK["Native Machine Stack\n(Zero Overhead)"]
    W -->|"Yes (MayWait)"| SM["Stackless State Machine\n(State ID + Region + Locals)"]
    SM --> SCH{"cluster.toml Scheduler"}
    SCH -->|"work_stealing"| WS["Work-Stealing Worker Deques"]
    SCH -->|"pinned"| PIN["Modulo Worker Queue (i mod cores)"]
    WS --> RED["Ordered yield Slots +\n4,096-Item Binary-Tree Float Reduction"]
    PIN --> RED
    SM -->|"@stage Cross-Node Call"| NET["Transport Negotiation:\nSHM -> GPU Link -> RDMA -> QUIC/TCP"]
    NET -->|"Node Lost"| NE["Typed NodeError +\n@checkpoint / Task Migration"]
```

1. **Unified Pointer & Owner Model (`S-MEM-12`, `S-MEM-13`)**:
   - Default 32-bit slot index addressing 16-byte granules (64 GiB addressable space per address space; `pointer_bits = 64` build flag expands to full 64-bit).
   - Shared global owner table maps slot ranges to owning task/region/backend (`tree` or `slab`), allowing zero-copy cross-package value exchange even when `[memory.packages]` assigns different backends per package (`S-SET-3`).
2. **Tree & Slab Allocators + Locked Whole-Region CLOCK Spill (`T-R` / `S-R`)**:
   - **Tree backend (`T-R`):** Bump-allocated hierarchical 64 KiB arena pages linked per task/scope; O(1) scope reset and O(1) page adoption on return/yield (`S-MEM-4`, `S-MEM-6`).
   - **Slab backend (`S-R`):** Segregated size-class slabs with an aligned **control-byte array** (`EMPTY | LIVE | PINNED | SPILLED` + 7-bit owner hash + CLOCK reference bit), probed 16/32 bytes at a time via SSE2/NEON/WASM SIMD (`R-MEM-9`).
   - **Locked Spill Unit — Whole-Region Spill (`T-R` for `tree`, `S-R` for `slab`):** Only **whole paused-task regions** and **whole old blackboard version pages** spill to disk under `spill = "disk"` (running tasks, `@pin` buffers, and `spill_policy = "forbid"` packages never spill). Because pointers inside a region are region-relative 32/64-bit offsets (`S-MEM-13`) and outward references target frozen immutable parent data, whole-region spill requires **zero internal pointer fixup**, flips one atomic state flag (`LIVE <-> SPILLED`) in the owner table, performs sequential contiguous I/O (`io_uring`/`pread`) for bounded p99.9 reload latency, and makes automated P3 pointer-safety proofs (`Z3 + cvc5 + Carcara`) airtight. (Single-slot spill `T-S`/`S-S` is explicitly rejected due to dereference indirection overhead and random IOPS fragmentation.)
   - **Zero-Storage Mode (`S-MEM-17..21`)**: Atomic byte counters per nested `mem.limit` boundary and global budget; exceeding a limit unwinds boundary `defer` frames, frees boundary scopes in O(1), and returns `MemoryError.Full(needed, limit)`; exceeding budget outside all boundaries traps `F008`.
   - **`Ring<T>` & `Board<T>`**: `Ring<T>` allocates a contiguous fixed-slot circular buffer once (flat accounting per `S-MEM-22`). `Board<T>` uses MVCC copy-on-write snapshots pinned to task start version (`S-MEM-14`), per-key single-flight lock for `get_or_make` (`S-MEM-15`), and deterministic commit ordering by `cap` round index (`S-MEM-16`).
3. **Stackless Coroutines, Exact C11 Frame ABI & Deterministic Scheduler (`S-EXE-1..4`, `S-SET-5`)**:
   - Waiting (`MayWait`) functions compile to strict ISO C11 state structs (zero compiler extensions, zero UB):
     ```c
     typedef struct prpl_task_hdr {
         uint32_t state;           /* resume label switched via ISO C11 switch(hdr.state) */
         uint32_t defer_mask;      /* bitmask of active defers; unwound MSB->LSB on every exit */
         prpl_region_t *region;    /* task-owned region handle */
         prpl_limit_t *boundary;   /* innermost active mem.limit boundary (or NULL) */
         prpl_poll_t (*step)(struct prpl_task_hdr *self);
     } prpl_task_hdr_t;
     ```
   - Every normal return, `or return`, `MemoryError.Full`, `cap` cancellation, or fault (`F001`–`F009`) branches to `cleanup:`, executes active `defer` bits in strict reverse order, and resets the scope in O(1).
   - Driven by a lock-free work-stealing deque (`work_stealing`) or modulo worker queue (`pinned`: round `i -> worker i % cores`).
   - `cap` loops pre-allocate an output slot vector indexed by round number so `yield` streams always preserve input order (`S-CON-7`).
   - Float reductions (`sum`, `min`, `max`, `mean`) partition input streams into exact 4,096-element chunks reduced via a fixed binary tree (`S-CON-9`), guaranteeing bit-identical IEEE 754 results regardless of core count.
4. **OS Capability Sandboxing (`R-BLD-4`)**:
   - On Linux, generated binary startup reads its embedded immutable capability descriptor (from `pkg.toml`) and installs **Landlock LSM** rulesets (restricting filesystem paths to read-only or write-allowed) and **seccomp-bpf** filters (blocking `socket`/`connect` when `net = false`, `execve` when `exec = false`, GPU ioctls when `gpu = false`) before entering `main`.
5. **Hardware-Speed OpenTelemetry (`R-OBS-1..4`)**:
   - **`mode = "off"` → literal `0 ns` overhead:** PIR/LLVM dead-code elimination removes every probe call so zero telemetry instructions exist in compiled hot loops.
   - **`mode = "stream"` / `"file"` → ~15–40 ns per span:** Span names and static attribute keys are interned to 32-bit integer IDs at compile time (zero heap string allocation on the hot path); timestamps read calibrated hardware cycle counters (`RDTSC` / `CNTVCT_EL0`) instead of `clock_gettime` syscalls; worker tasks append fixed-size records into thread-local lock-free SPSC ring buffers drained by a dedicated background binary OTLP/Protobuf batcher (dropping with an atomic counter if full, never blocking tasks). Embedded profile writes spans to a static circular ring buffer. Trace context and embedded `service.version` propagate automatically across `cap` tasks, `mem.limit` boundaries, and `@stage` transports.
6. **Distributed `@stage` Runtime (`S-L3-7..8`, `R-DST-2`)**:
   - Transport negotiation probes POSIX/memfd shared memory -> CUDA IPC/NVLink -> libibverbs RDMA -> QUIC/TCP.
   - Closed-value task serialization captures `{ fn_id, state_id, region_pages, frozen_parent_sha256_refs }` for `@checkpoint`, `prpl resume`, and live cross-node migration.

---

### Decision 4b: Rich Package Metadata, Git Provenance, Authorship & Package-Level Memory Approach Contracts

To elevate PRPL's package manager (`S-PKG-1..29`) into a full production ecosystem while letting packages distinguish and safely negotiate their own memory approaches without breaking whole-program control (`S-MEM-11`) or zero-copy cross-package ABI (`S-MEM-12`), `pkg.toml` adopts a unified manifest and memory-contract schema:

```toml
[package]
name = "vault"
version = "1.2.0"                         # Strict SemVer 2.0.0; major defines identity (vault@1)
prpl = ">=1.0, <2.0"                      # Compatible PRPL spec/compiler range
level = 3                                 # 1 (Script), 2 (App), 3 (System)
owner = "prpl-foundation"                 # Explicit package owner (person, team, or org entity)
description = "Authenticated encryption and key management with zero-spill memory."
readme = "README.md"
license = "MIT"                           # Validated SPDX expression
license_file = "LICENSE"                  # Verified present in package tree
repository = "https://github.com/org/prpl-vault"
homepage = "https://prpl-vault.example"
keywords = ["crypto", "security", "zero-spill"]
categories = ["cryptography"]
# deprecated = "Use vault@2 instead."     # Optional deprecation notice surfaced by prpl check

[licenses]
allow = ["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC"]
deny = ["GPL-3.0-only", "AGPL-3.0-only", "SSPL-1.0"]
allow_unlicensed = false                  # Missing/unknown SPDX fails statically with E052
exceptions = [                            # Explicit audited override (reason required)
    # { package = "legacy@1", license = "MPL-2.0", reason = "isolated dynamic boundary" }
]

[[package.authors]]
name = "Ada Lovelace"
email = "ada@example.org"
url = "https://example.org/ada"
role = "creator"                          # creator | maintainer | contributor

[package.provenance]
signing = "sigstore"                      # sigstore | ssh | gpg (verified on prpl publish)
require_clean_git = true                  # stamps exact git_rev & signed tag into registry/lockfile

[release]
default_branch = "main"                   # Primary branch allowed for stable releases
release_branches = ["main", "release/*"]  # Stable & LTS maintenance/backport branches
prerelease_branches = ["next", "dev"]     # Branches allowed to cut --pre alpha|beta|rc releases
channels = ["stable", "rc", "beta", "alpha"]
tag_format = "v{version}"                 # Or "{name}@v{version}" for workspace members
auto_version = "compiler"                 # compiler (API+caps+mem+commits) | manual (still blocks E051)
changelog = "CHANGELOG.md"                # Autogenerated ASD-STE100 / ISO 24495-1 changelog
sign_tags = true                          # Signed git tags + Cosign release attestations

[memory]
preferred = "slab"                        # Advisory hint -> W002 if app overrides in cluster.toml
supported = ["tree", "slab", "fixed_slab"] # Compatibility set -> E049 if app assigns unsupported backend
zero_storage_safe = true                  # Statically verified against S-MEM-20 (E049 if false in zero-storage app)
spill_policy = "forbid"                   # allow | forbid (NO_SPILL + zero-on-free) | pin_only
pointer_bits = "any"                      # 32 | 64 | "any"
isolation = "isolated_arena"              # shared_owner_table (default zero-copy) | isolated_arena

[dependencies]
geo  = { git = "https://github.com/org/mono.git", tag = "v2.1.0", subdir = "libs/geo" }
netx = { git = "https://github.com/org/netx.git", branch = "release/2.x" }
hash = { git = "https://github.com/org/hash.git", rev = "a1b2c3d4e5f6" }
ui   = { git = "https://github.com/org/ui.git",   release = "latest-stable" }
csv  = { version = "1.4.0", capabilities = { fs = "read" } }
tls  = { version = "1.4.2", freeze = true, reason = "FIPS-audited release; 1.5.0 pending review." }

[[freeze]]                                # Also supports freezing transitive dependencies (or [workspace.freeze])
package = "asn1@1"
version = "1.1.0"
reason = "Regression in 1.1.1 breaks DER parsing; tracked in issue #412."
issue = "#412"
```

**How Memory Approaches Are Distinguished & Handled Across Packages:**

```mermaid
sequenceDiagram
    participant App as App (cluster.toml)
    participant Pkg as prpl-pkg (MVS + Lock)
    participant Chk as prpl-check (Contracts)
    participant RT as libprpl_rt (Owner Table + Sandbox)

    App->>Pkg: Load workspace, git/registry deps, prpl.lock
    Pkg-->>Chk: Verified SHA-256 trees, capabilities, [memory] contracts
    Chk->>Chk: Check cluster.toml backends in pkg.supported (else E049)
    Chk->>Chk: Check preferred overrides (W002) & zero_storage_safe (E049)
    Chk->>Chk: Check pointer_bits & capability attenuation (E015)
    Chk-->>RT: Emit unified slot ABI + embedded sandbox manifest
    RT->>RT: Install Linux seccomp-bpf + Landlock before main()
    RT->>RT: Tag NO_SPILL / isolated_arena in Owner Table
    RT-->>App: Zero-copy cross-package execution + profile --by-package
```

1. **Static Contract Resolution (Compile Time):** `prpl-pkg` + `prpl-check` resolve every package's `[memory]` contract against the application's `cluster.toml` (`[memory]` and `[memory.packages]`):
   - **Backend compatibility (`E049`):** Every package's assigned backend (global or per-package override) MUST be in its `supported` list; overriding `preferred` emits `W002` (`S-SET-4`).
   - **Zero-storage verification (`E049`):** If a package declares `zero_storage_safe = true`, `prpl check` and `prpl publish` statically verify it obeys `S-MEM-20`. If a zero-storage app (`spill = "none"`) imports a package with `zero_storage_safe = false`, calls must be enclosed in `mem.limit` or fail with `E049`.
   - **Pointer width (`E049`):** If any dependency requires `pointer_bits = 64`, the whole build must use `pointer_bits = 64` (or fail cleanly with an actionable fix).
2. **Runtime Owner-Table Enforcement (`libprpl_rt`):**
   - Each region descriptor in the unified owner table records `{ pkg_id, backend_kind, spill_policy, isolation_mode }`.
   - **`shared_owner_table` (default):** Different packages can run `tree` and `slab` side-by-side (`[memory.packages]`) while passing values zero-copy via unified 32/64-bit slot offsets (`S-MEM-12`).
   - **`spill_policy = "forbid"`:** Even when the app enables `spill = "disk"`, regions tagged `NO_SPILL` are skipped by CLOCK eviction and wiped with volatile zero-fill on O(1) scope exit—protecting cryptographic keys and secrets from leaking to NVMe swap/spill files.
   - **`isolation = "isolated_arena"`:** Allocates from a dedicated package-private arena/slab pool (useful for untrusted parsers or secret modules), performing validated ownership handoff at package boundaries and reporting separate memory budgets in `prpl profile --by-package` and OpenTelemetry (`prpl.package`, `prpl.memory.backend`).
3. **Verification, Provenance & AI Discoverability:**
   - `prpl test` and `prpl publish` automatically verify package tests across **every backend in `supported`** (and zero-storage mode if `zero_storage_safe = true`).
   - `prpl publish` requires valid metadata (`E050` on missing description/SPDX license/authors, STE >20-word description, or dirty git tree), stamps the exact `git_rev` and publisher signature, populates CycloneDX SBOM author/supplier fields, and exposes memory badges in registry search and `prpl sig`.

---

### Decision 4c: Deterministic Package Locking (`prpl.lock`) & Compiler-Verified Auto-Versioning (`prpl version`)

Locking and versioning are treated as **compiler-verified build invariants**, not fragile manual conventions:

```mermaid
flowchart LR
    DEV["Source + pkg.toml +\ncluster.toml + Git History"] --> DIFF["Compiler Semantic Diff\nExported AST/Types/Limits/Errors\n+ Capabilities + [memory] + @stage"]
    DEV --> CC["Conventional Commits\n(feat / fix / perf / BREAKING)"]
    DIFF --> MAX{"Strictest Bump:\nmax(Compiler Diff, Commits)"}
    CC --> MAX
    MAX -->|"Under-bump attempt"| E51["Error E051:\nBreaking Change Requires Major"]
    MAX -->|"Valid Bump"| VER["prpl version --auto\nUpdate pkg.toml + Workspace\nWrite STE CHANGELOG.md\nCreate Signed Git Tag"]
    VER --> LCK["prpl lock\nMVS Resolution + api_sha256\nGit SHA + Tree/Artifact SHA-256\nAttenuated Caps + Memory Contract"]
    LCK --> FRZ["prpl build --frozen (CI / Release)\nOffline Only | E033 on Drift/Tamper\nEmbed version + git_rev + lock_sha256"]
```

1. **Complete `prpl.lock` v1 Schema (Offline-Safe & Tamper-Evident):**
   ```toml
   lockfile_version = 1
   prpl_toolchain = ">=1.0, <2.0"

   [[root]]
   name = "billing"
   version = "1.3.0"
   api_sha256 = "9f4b2c..."                  # Canonical hash of exported public API surface

   [[package]]
   identity = "geo@2"
   version = "2.1.0"
   owner = "geo-maintainers"
   license = "MIT"
   frozen = false
   # freeze_reason = "..."                  # Populated when frozen = true; audited in prpl sec & SBOM
   source = { git = "https://github.com/org/mono.git", commit = "a1b2c3d4...", subdir = "libs/geo" }
   tree_sha256 = "e3b0c4..."
   artifact_sha256 = "7d865e..."
   provenance = "sigstore:https://rekor.sigstore.dev/..."
   capabilities = { fs = "read", net = false }
   memory_contract = { supported = ["tree", "slab"], zero_storage_safe = true, spill_policy = "allow", pointer_bits = "any", isolation = "shared_owner_table" }
   deps = ["csv@1"]
   ```
   - `prpl lock` resolves MVS deterministically and prints a structured diff highlighting dependency additions/upgrades, capability changes, and memory-contract shifts.
   - `prpl lock --check` verifies lockfile freshness and all cached hashes without modifying disk (`E033` on staleness or tamper).
   - `prpl build --frozen` (default under `--ci` and `--release`) disables network access and forbids lockfile edits (`E033` if any entry is missing or mismatched).
   - `prpl lock --upgrade [pkg]` explicitly upgrades locked versions within the same major identity (`--major` required for cross-major bumps), never upgrades frozen packages (`freeze = true` / `[[freeze]]` / `[workspace.freeze]`), fails with `E053` on missing freeze reason or conflicting MVS minimum, and warns with `W004` when a newer security advisory fix exists above a frozen version.

2. **Compiler-Verified Auto-Versioning (`prpl version`):**
   - Unlike commit-only tools where a mislabeled `fix:` commit can ship a silent breaking change, `prpl version` extracts the canonical typed export graph, refinement limits (`int(lo, hi)`), error unions (`T or E`), `@pack`/`@align` layouts, `[capabilities]`, `[memory]` contracts, and `@stage`/CLI schemas and diffs them against the previous signed git tag or published registry version.
   - The computed bump is `max(compiler_semantic_diff, conventional_commit_signal)`:
     - **MAJOR** (or `0.Y+1.0` pre-1.0): removed/renamed export, incompatible type/layout change, narrowed input limit, widened returned error union, newly required capability, dropped supported memory backend, or weakened `zero_storage_safe`/`spill_policy`.
     - **MINOR**: additive exports, optional params with defaults, widened input limits, narrowed error unions, added supported memory backend, or `feat:` commit.
     - **PATCH**: unchanged `api_sha256`, capabilities, and memory contract (internal bugfix/optimization).
   - Trying to force a lower bump than the compiler-proven minimum fails with **`E051`**.
   - `prpl version --auto` (with `--explain`, `--pre alpha|beta|rc`, `--json`) atomically updates `pkg.toml` (and workspace dependents), refreshes `prpl.lock`, writes a ≤20-word-per-sentence ASD-STE100 / ISO 24495-1 `CHANGELOG.md` entry, creates a signed git tag (`vX.Y.Z` or `<pkg>@vX.Y.Z`), and embeds `version`, `git_rev`, and `lock_sha256` directly into compiled binaries (exposed via `std/meta` and OpenTelemetry `service.version`).

---

### Decision 5: Code Guidelines & `S-CNF-4` Self-Compliance Standards

PRPL's own normative rule `S-CNF-4` mandates that the implementation pass the same caliber of quality gates it enforces on PRPL user code:

| Area | Normative Standard & Enforcement Tool |
|---|---|
| **Rust Compiler Crates** | `rustfmt --check`; `cargo clippy --all-targets -- -D warnings -W clippy::pedantic`; `#![deny(unsafe_code)]` in all frontend/checker/PIR/optimizer/CLI crates; max cyclomatic/cognitive complexity enforced via `clippy::cognitive_complexity = 15` and `clippy::too_many_lines = 80`; zero unused deps/code (`cargo-udeps` / `cargo-machete`). |
| **Pure C11 Runtime (`libprpl_rt`)** | Strict CERT C / MISRA-aligned ISO C11 (`clang-format`, `clang-tidy`, `cppcheck`, `-std=c11 -Wall -Wextra -Werror -Wconversion`); zero signed-overflow UB; every pointer/allocator primitive verified by a **CBMC** bounded model-checking harness, ASan/UBSan/TSan/MSan, and **Mull** (≥80% kill score). |
| **Diagnostics & Docs** | **ASD-STE100 (Simplified Technical English, ANSI-aligned)** & **ISO 24495-1:2023 (Plain Language)**: hard ceiling of **≤20 words per sentence** (`S-DOC-3`), active voice, imperative procedures, zero unapproved jargon/nominalizations, controlled one-word-one-meaning PRPL glossary (`SPEC.md` Appendix B), 3-part diagnostic format (`what/where`, `why`, `exact fix`, `S-DIA-1`), enforced by **Vale** (`.vale.ini` + `styles/PRPL-STE/` + `styles/ISO-24495-1/`) and PRPL's deterministic prose checker (`E039`). |
| **Governance & Changes** | Conventional Commits; Architecture Decision Records (ADRs) for IR/ABI/runtime changes; `CODEOWNERS` requiring security/formal-methods sign-off on `prpl-check`, `libprpl_rt`, and `formal/`. |

---

### Decision 6: Multi-Tier Testing, Differential Fuzzing & Industry-Standard Mutation Testing

| Layer | Industry-Standard Tools | Scope & Quantitative Exit Gates |
|---|---|---|
| **Unit Testing** | `cargo-nextest`, `rstest` (table cases), `insta` (AST/PIR/diagnostic snapshots), `proptest` (round-trip parser/formatter/unit-algebra properties) | >=85% line coverage & >=80% branch coverage (`cargo-llvm-cov`) on all frontend, typecheck, taint, PIR, and optimizer crates. |
| **Integration Testing** | `cargo-nextest` workspace tests, `trybuild`/golden harness, LSP JSON-RPC harness | Cross-pass compiler pipelines, MVS/lockfile/workspace/capability tests, tree vs. slab parity, scheduler `work_stealing` vs. `pinned` parity. |
| **End-to-End Testing** | Conformance differential runner (Rust + Python P0 oracle), `prpl doc --check`, Playwright (Web IDE + WASM Playground), Docker Compose 3-node chaos harness | 100% of 167+ conformance cases byte-for-byte identical across VM == C11 == JIT == WASM; both books up to date; 22+ browser steps pass; node-loss/partition chaos tests pass. |
| **Continuous Fuzzing** | `cargo-fuzz` (libFuzzer) with `prpl.gbnf`-driven grammar generator + `prpl-smith` differential fuzzer | Zero crashes/panics/UB/divergences across nightly 4-hour fuzz runs; regressions frozen into `conformance/regressions/`. |
| **Mutation Testing (Rust)** | **`cargo-mutants`** (`--in-diff --in-place` on PRs; sharded `--shard k/n` full sweeps nightly; `error_values` configured in `.cargo/mutants.toml`) | 0 unreviewed surviving mutants on PR diffs; >=80% kill score on `prpl-syntax`, `prpl-check`, `prpl-pir`, `prpl-opt`, and backend adapters; every `#[mutants::skip]` requires an audited reason comment. |
| **Mutation Testing (C11 Runtime)** | **`Mull`** (LLVM IR mutation testing via `mull-runner`) | >=80% mutation kill score on `libprpl_rt` allocator, ring queue, trampoline, and overflow-check helpers. |
| **Mutation Testing (Web IDE / Playground)** | **`StrykerJS`** (`@stryker-mutator/core`) | >=80% mutation kill score on TypeScript LSP client, Monaco PRPL grammar helpers, and sandbox bridge. |
| **PRPL User Mutation (`prpl mutate`)** | Compiled **Mutant Schemata** (super-mutant PIR instrumentation controlled by `PRPL_MUTANT_ID` env var) | Compiles once per package instead of N times; integrates `@e2e` child-process propagation (`S-TST-14`) and `F006` step-limit killing. |
| **Performance & Tail-Latency** | `criterion` benchmarks, simulated-clock p99/p99.9 compaction/spill harness, `std/probe` compute probes | Zero regressions >5% on compile speed or runtime throughput; p99.9 pause strictly within budget. |

---

### Decision 6b: E2E-Generated Documentation, Autogenerated Repository `README.md` & Plain-Language Standards

Documentation is treated as a **compiled artifact of passing E2E tests**, never a hand-maintained markdown file that can drift from the language or binary behavior:

```mermaid
graph LR
    U["Unit + Integration\nDoc Tests"] --> IB["docs/internals/\nCompiler & Runtime Book"]
    E["E2E Tests\n(VM Oracle == Compiled Binary)"] --> LB["docs/language/\nPRPL Language Book + kb.json"]
    E --> MAN["man/ + prpl help\nCLI Man Pages"]
    E --> RM["README.md\nAutogenerated Repo Root"]
    LB --> V{"Vale (ASD-STE100 + ISO 24495-1)\n+ prpl.gbnf + --check Drift Gate"}
    IB --> V
    MAN --> V
    RM --> V
    V -->|"any fail or 1-byte drift"| FAIL["CI Fails (Zero Files Written)"]
```

- **Mandatory Three-Tier Coverage (Unit, Integration, E2E):** Every delivered subsystem (compiler crates, runtime `libprpl_rt`, package manager, LSP, IDE/playground) MUST provide non-empty `unit`, `integration`, and `e2e` suites; an empty tier fails the test runner (preserving and extending `vm/tests/run.py` discipline).
- **Four Autogenerated Documentation Outputs:**
  1. **Language Book (`docs/language/`):** Generated from passing E2E PRPL doc tests (`@doc("section/page")` + `///` Markdown) executed on **both** the VM oracle and compiled native binaries, ensuring byte-for-byte parity. Every page renders title, prose, exact recipe, helpers/factories, real stdout/stderr output, and a 12-hex SHA-256 fingerprint, plus `index.md` with Mermaid section map, `book.md`, and `kb.json`.
  2. **Compiler & Runtime Internals Book (`docs/internals/`):** Generated from the Rust/C11 compiler and runtime's own unit, integration, and E2E doc tests.
  3. **CLI Man Pages & `prpl help`:** Generated directly from E2E CLI tests (`R-TOOL-10`).
  4. **Repository Root `README.md`:** Autogenerated by the E2E suite (`prpl doc --readme`) from verified quickstart recipes, real CLI command outputs, live machine-generated summary tables (conformance count, traceability %, coverage %, `cargo-mutants`/`Mull`/`StrykerJS` scores, `Carcara`/CBMC/Alive2/Quint proof counts), Mermaid architecture overview, and links to both books. Manual edits to `README.md` are rejected by `prpl doc --readme --check` in CI.
- **Atomic & Deterministic Generation:** If any test fails, **zero** files are written. Output contains zero timestamps or host paths (`S-KB-8`) so `--check` enforces strict byte-for-byte equality in CI.
- **Automated Standards Enforcement (ASD-STE100 / ANSI & ISO 24495-1:2023):**
  - **Vale** runs in the PR Fast Gate with two curated rulepacks (`styles/PRPL-STE/` and `styles/ISO-24495-1/`): hard **≤20-word sentence ceiling**, active-voice enforcement, imperative mood for instructions, ban on nominalizations and non-approved synonyms (`utilize → use`, `terminate → stop`, `calculate → find`), paragraph length cap (≤6 sentences), Flesch-Kincaid readability ceiling, and PRPL glossary consistency (`SPEC.md` Appendix B).
  - Every PRPL code block inside `README.md`, `SPEC.md`, `llms.txt`, and both books is parsed by `prpl.gbnf` (and `llguidance`) so syntax drift is impossible.

---

### Decision 7: Fast Automated Multi-Layered Formal Verification Strategy

Rather than slow interactive theorem proving (manual tactic wrestling) or trusting a single unverified SMT solver, verification uses **four lightweight, 100% automated, proof-checked layers** that run in seconds to minutes:

1. **Dual-Solver SMT (`Z3` + `cvc5`) + `Carcara` Alethe Proof-Certificate Checker (`formal/smt-alethe/`):**
   - Verifies P1 (Type Safety: Progress & Preservation), P2 (`cap` Frame-Rule Determinism), P3 (Outward-Reference Region Safety + `mem.limit` early-exit + whole-region CLOCK spill `T-R`/`S-R`), P4 (Fixed-Tree Reduction Determinism), P5 (Non-Interference Taint & Unchecked-Error Absence), all 5 negative controls, and expanded PRPL Core (functions, structural/packed records, `let mut`, `for`/`cap`).
   - Every lemma is emitted as standard SMT-LIB2 and solved independently by **both Z3 (MIT)** and **cvc5 (BSD-3-Clause)**; `cvc5 --proof-format-mode=alethe` produces an **Alethe proof certificate** verified by **Carcara** (standalone Rust proof checker, Apache-2.0)—giving independent small-checker mathematical assurance in seconds with zero manual tactic maintenance.
2. **CBMC C11 Bounded Model Checker (`formal/cbmc/`):**
   - Bit-precise bounded model checking of every low-level primitive in pure C11 `libprpl_rt` (slab SIMD control-byte probe, whole-region `LIVE <-> SPILLED` transitions, 32/64-bit granule pointer arithmetic, `Ring<T>` circular indexing, O(1) scope reset, `defer_mask` unwinding, and MVCC blackboard version reclamation) proving absence of UB, integer overflow, null/dangling dereference, and out-of-bounds memory access under ISO C11 semantics. (Compiler Rust crates enforce `#![deny(unsafe_code)]`, eliminating unsafe Rust attack surface entirely.)
3. **Alive2 / Z3 Translation Validation (`formal/ir-val/`):**
   - Automated SMT refinement checks verifying that `prpl-opt` PIR transformations (constant folding, bounds-check elimination, stream fusion, SIMD vectorization) and LLVM IR outputs refine the unoptimized PIR semantics for all inputs, including exact `F002`/`F003` fault preservation.
4. **Quint Protocol Model Checking (`formal/quint/`):**
   - Executable, developer-friendly formal specifications (modern TLA+ syntax backed by Apalache, Apache-2.0) verifying the concurrent work-stealing/pinned scheduler, structured `cap` cancellation with `defer` unwinding, single-flight `board.get_or_make`, and distributed `@stage` checkpoint/migration under arbitrary message delays, node crashes, and split networks (`R-DST-2`, `R-DST-3`).

---

### Decision 8: AppSec, STRIDE Threat Model & Supply-Chain Pipeline

**STRIDE Threat Model for the PRPL Toolchain & Runtime:**
- *Malicious `.prpl` source inputs (DoS / Compiler Exploit)* → Bounded recursion/depth limits in lexer/parser/monomorphizer, memory-safe Rust frontend, continuous `cargo-fuzz` corpus.
- *Compile-time `@decorator` abuse (`S-DEC-5`)* → Decorators execute inside a deterministic, capability-free, step-bounded and memory-bounded compile-time sandbox (no FS/net/exec access).
- *Dependency & Registry Tampering* → Mandatory SHA-256 tree hashes in `prpl.lock` (`E033`), capability attenuation (`S-PKG-28`), and `cargo-deny`/`cargo-audit` for the compiler's own dependencies.
- *FFI / Unsafe Escape Bypass* → Mandatory `@allow_unsafe("reason")`, `ffi` capability, OS-level Linux seccomp-bpf + Landlock enforcement (`R-BLD-4`), and escape-hatch audit trails in `prpl sec`.
- *Web IDE / Playground Container Escape* → Client-side WASM playground eliminates server execution for interactive exploration; Dockerized IDE retains uid 10001, read-only rootfs, dropped Linux caps, internal-only network, and strict CPU/RAM/PID/timeout quotas.

**Automated AppSec Controls:**
- **SAST**: GitHub **CodeQL** (Rust, C/C++, JS/TS) + **Semgrep** custom rulesets (banning unchecked casts, weak crypto, unguarded `unsafe`, command injection in build/package drivers).
- **Dynamic Sanitizers**: `cargo miri test` on Rust unsafe code; Clang **ASan + UBSan + TSan + MSan** builds of `libprpl_rt` and C11-compiled conformance suites.
- **SCA & License Governance**: `cargo-audit` (RustSec) + `cargo-deny` (SPDX license allowlist, banned crate list, advisory deny-on-high/critical).
- **Secrets & Crypto**: **Gitleaks** pre-commit & CI scan with zero escape hatches (mirroring `S-CMP-6`).
- **Release Supply Chain**: **CycloneDX** SBOM (`cargo-cyclonedx` / `syft`), **SLSA Level 3** provenance attestations, **Sigstore Cosign** keyless signing for binaries and OCI container images, and dual-host reproducible build verification (`R-BLD-8`).

---

### Decision 9: Local-First Delivery Pipeline, Git Hooks, Issue-Only Governance, GitHub Pages & Component Inventory

The public repository runs with **GitHub Actions disabled**, **Pull Requests disabled**, **Issue-Based Contribution Templates enabled** (`.github/ISSUE_TEMPLATE/` for bugs, RFCs, spec feedback, security disclosure), and **GitHub Pages enabled** to host the E2E-autogenerated language/internals docs alongside the client-side WASM Web IDE/JIT demo. All quality, security, mutation, and formal gates run **locally** inside the pinned `ci-toolchain` container via versioned `.githooks/` (self-tested by `tests/hooks/`) and local runner scripts:

```mermaid
graph TD
    CM["commit-msg + pre-commit Hooks (< 30s)\nConventional Commit, rustfmt, clippy, clang-format,\nGitleaks, Vale ASD-STE100/ISO 24495-1,\nprpl.gbnf, cargo-deny, Zero-Junk Check"] --> PP["pre-push Hook (< 15 min)\nNon-empty unit/int/E2E tiers, VM==C11 diff,\ncargo-mutants --in-diff, ASan/UBSan,\nprpl doc --readme --check, Pages freshness, cargo-audit"]
    PP --> DEEP["Local Deep Gate (scripts/verify_deep.sh)\nFull sharded cargo-mutants + Mull + StrykerJS,\nZ3+cvc5+Carcara + CBMC + Alive2 + Quint,\n4h cargo-fuzz + prpl-smith diff fuzz,\ncross-target matrix + benchmarks + auto-clean"]
    DEEP --> REL["Local Release & GitHub Pages Gate (scripts/verify_release.sh)\nDual-host reproducible SHA-256 + Cosign + SBOM + SLSA L3,\nPublish GitHub Pages (Docs + WASM Live-JIT Web IDE),\nSigned v1.0 Installers + 1B-Model & Learner Reports"]
```

**Exact Hook & Local Gate Execution Matrix (What Runs Where & Hygiene Policy):**

| Gate / Trigger | Target Time | Exact Checks Executed | Cleanup & Failure Policy |
|---|---|---|---|
| **`.githooks/commit-msg`** *(every commit)* | `< 1 s` | Conventional Commits format (`feat`/`fix`/`docs`/`refactor`/`test`/`chore`), optional `Refs #N`/`Fixes #N`, ≤20-word subject line. | Blocks commit immediately with 1-line example fix. |
| **`.githooks/pre-commit`** *(every commit, staged files only)* | `< 30 s` | `rustfmt --check`, `cargo clippy -- -D warnings`, `clang-format --dry-run -Werror`, **Gitleaks** staged secret scan, **Vale** (ASD-STE100 + ISO 24495-1) on staged docs, `prpl.gbnf` check, `cargo deny check licenses` (when `Cargo.*` staged), and **Zero-Junk Gate** blocking temp scripts, `.coverage*`, `mutants.out/`, `*.tmp`, or compiled binaries from being staged. | Zero temp files left behind; blocks commit on any violation. |
| **`.githooks/pre-push`** *(every push to remote)* | `5–15 min` | Non-empty `unit`/`integration`/`e2e` suites (`cargo nextest`), VM-oracle differential conformance, `cargo-mutants --in-diff --in-place`, ASan+UBSan on touched C11, `prpl doc --readme --check`, GitHub Pages bundle freshness check, traceability check, `cargo audit`, and `tests/hooks/` self-check when hooks change. | `trap` auto-clears `mutants.out/` & transient temp dirs (`scripts/clean.sh --transient`); blocks push on any failure. |
| **`scripts/verify_deep.sh`** *(local pre-milestone / pre-release)* | `20–60 min` | Sharded full `cargo-mutants`, **Mull** (C11 ≥80%), **StrykerJS** (IDE ≥80%), **Z3 + cvc5 + Carcara** Alethe proof certificates, **CBMC**, **Alive2**, **Quint**, `cargo-fuzz` + `prpl-smith`, cross-target matrix (WASM/QEMU/Lavapipe), tail-latency & `criterion` benchmarks. | Runs inside ephemeral container or isolated tmpfs; cleans all scratch artifacts automatically on exit. |
| **`scripts/verify_release.sh`** *(version cut / Pages deploy)* | `15–30 min` | Dual-host SHA-256 reproducibility, CycloneDX SBOM, `THIRD_PARTY_LICENSES.txt`, SLSA L3 provenance, Cosign signing, GitHub Pages Playwright E2E, clean-host binary install check. | Only tags/publishes if 100% green and working tree is clean (`scripts/clean.sh --verify`). |

**Extensive Component & Researched Parts Inventory (Workspace Crate Map):**

| Subsystem / Crate | Needed Parts & Responsibilities | Researched Libraries / Standards | Spec & Requirement Coverage |
|---|---|---|---|
| `crates/prpl-syntax` | Lexer, lossless CST, AST, `prpl.gbnf` generator & validator, `prpl fmt` | `rowan` (CST), `logos` or hand-tuned DFA lexer, `llguidance` CI cross-check | `S-LEX-1..8`, `S-SYN-1..10`, `R-SYN-1..12` |
| `crates/prpl-diag` | Error catalog (`E001`–`E054`, `W001`–`W004`, `F001`–`F009`), JSON patches, STE <=20-word validator | `ariadne` / `miette` (terminal), `serde_json` (JSON contract) | `S-DOC-3`, `S-DIA-1..2`, `S-TOOL-2` |
| `crates/prpl-pkg` | Folder packages, MVS resolver, rich `pkg.toml` metadata (`owner`, `license_file`, SemVer, git `branch`/`tag`/`rev`/`release`/`subdir`, `[release]` policies, descriptions, SPDX, authorship/signing, `E050`), transitive `[licenses]` allow/deny/exceptions (`E052`, `THIRD_PARTY_LICENSES.txt`), `[memory]` contracts (`E049`/`W002`), offline-verifiable `prpl.lock` (`--check`/`--frozen`/`--upgrade`, `E033`) + audited per-package version freezing (`[[freeze]]`, `E053`/`W004`), compiler-verified auto-versioning (`prpl version`, `E051`, STE `CHANGELOG.md`, signed git tags), workspaces, registries, SemVer `publish` | `toml`, `sha2`, `semver`, `spdx`, `gix`/`git2`, `reqwest` (rustls) | `S-PKG-1..29`, `R-PKG-1..12` |
| `crates/prpl-check` | Level gating, type/unit/shape inference & narrowing, taint analysis, compliance gates, `mem.limit` boundaries, `cluster.toml` validator | Custom bidirectional checker + dataflow taint lattice | `S-LVL-1..4`, `S-TYP-1..35`, `S-CHK-1..8`, `S-CMP-1..6`, `S-SEC-1..5`, `S-SET-1..8`, `S-MEM-20` |
| `crates/prpl-expand` | Sandboxed compile-time `@decorator` evaluator, monomorphizer, tree shaker (`prpl shake`) | Bounded bytecode evaluator over typed AST | `S-DEC-1..7`, `S-TYP-16`, `S-FN-4`, `S-TOOL-6` |
| `crates/prpl-pir` | Typed region/scope/taint/wait SSA IR, PIR verifier, `as` streaming validator lowering | Custom arena-allocated SSA IR + dominance verifier | `S-TYP-26`, `S-TYP-31`, `S-EXE-1..3`, `S-MEM-1..6` |
| `crates/prpl-opt` | Inlining, stack escape analysis, proof/assert BCE, constant folding, stream fusion, SIMD loop vectorizer | Custom PIR passes + Alive2/Z3 translation validation | `R-BLD-5`, `R-BLD-6` |
| `crates/prpl-vm` | Tier-0 reference interpreter, simulated clock/spill/compaction/cluster simulator, `std/probe` exact stepper | Rust PIR interpreter (replaces Python VM after P1/P2 parity) | `S-DOC-5`, `R-DST-3`, `R-MEM-9..12`, `R-TST-7` |
| `crates/prpl-backend-c11` | Strict ISO C11 emitter, stackless state machines, embedded `no_std` profile, cross-build driver | Bundled `clang` / `zig cc`, `musl` sysroots | `R-BLD-1`, `R-BLD-3`, `R-BLD-8`, `S-EXE-1..4`, `S-L3-1..4/9` |
| `crates/prpl-backend-cranelift` | Tier-1 JIT + interactive `prpl repl` with hot-function tier-up | `cranelift-codegen`, `cranelift-jit`, `cranelift-module`, `rustyline` | `R-BLD-7` |
| `crates/prpl-backend-llvm` | Tier-2 peak optimizer, SIMD codegen, WASM/WASI (`wasm32-wasip2`, browser) | `inkwell` (LLVM), `wasm-opt` / `wasmtime` CI test runner | `R-BLD-2`, `R-BLD-5`, `R-BLD-6` |
| `crates/prpl-backend-gpu` | `@gpu fn` kernel lowering to SPIR-V and PTX + host buffer marshaling | `rspirv`, `wgpu` / Vulkan (Lavapipe CI), LLVM NVPTX | `S-L3-5`, `S-L3-6`, `R-L3-3` |
| `crates/prpl-backend-smt` | `prove` block bounded symbolic execution -> SMT-LIB2 + plain-English counterexamples | `z3` (static lib / bundled binary), `cvc5` optional adapter | `S-VER-1..5`, `R-VER-1` |
| `runtime/c11` (`libprpl_rt`) | Pure MIT C11 runtime (zero Rust in user binaries): tree & slab allocators, SIMD control bytes, whole-region CLOCK spill (`T-R`/`S-R`), compaction, `mem.limit`, `Ring<T>`, `Board<T>`, trampoline, scheduler, seccomp/Landlock, hardware-speed OTel (`RDTSC`/SPSC rings), `@stage` transport | Strict ISO C11, `liburing`/kqueue/IOCP, `landlock`/`seccomp`, QUIC/TCP, OTLP Protobuf, verified with CBMC, ASan/UBSan/TSan/MSan & `Mull` | `S-MEM-1..23`, `S-CON-1..9`, `S-EXE-1..6`, `S-L3-7..8`, `R-BLD-4`, `R-OBS-1..4`, `R-DST-1..2` |
| `crates/prpl-test` | Test runner (`unit`/`integration`/`e2e`), table cases, factories, snapshots, coverage, mutant-schemata `prpl mutate`, `--fuzz`, `prpl doc` & man pages | `proptest`/seeded PRNG, `similar` (diffs), `pulldown-cmark`, `roff` | `S-TST-1..14`, `S-KB-1..8`, `R-TST-1..13`, `R-TOOL-10` |
| `crates/prpl-stdlib` | All 39 built-ins (38 Appendix A + `byte_len`) + 22 `std/*` modules (`http`, `db`, `board`, `bits` with full bitwise ops, `gpu`, `os`, `fs`, `html`, `once`, `csv`, `json`, `stats`, `text`, `map`, `set`, `buf` with `Buf<T>`/`ByteBuf`, `testing`, `mem`, `queue`, `pool`, `probe`, `meta`) with deterministic insertion-ordered `Map`/`Set`, target availability gating (Native / WASM / `no_std` Embedded), taint & capability annotations | Rust + `libprpl_rt` bindings (`ureq`/`hyper` rustls, `rusqlite`, `csv`, `serde_json`, `std/mem`, `std/queue`, `std/buf`, `std/meta`) | Appendix A, `S-PKG-27`, `S-SEC-1..4`, `S-CHK-7` |
| `crates/prpl-lsp` & `editors/` | Full LSP (diagnostics, completion, hover, def, outline, quick fixes, rename, format), generated TextMate & tree-sitter grammars, Docker Web IDE cutover onto native `prpl`, client-side WASM Playground | `tower-lsp`, `tree-sitter`, `wasm-bindgen`, Monaco, Docker Compose | `R-TOOL-8`, `R-TOOL-9`, `R-TOOL-12` |
| `crates/prpl-interop` | Python bindings, Arrow & Parquet zero-copy schema validation for `as` | `pyo3`, `arrow-rs`, `parquet` | `S-TYP-25`, `R-TOOL-13` |
| `crates/prpl-cli` | Unified `prpl` binary orchestrating all 22 subcommands (including `lock` & `version`), shell completions, `prpl sig`, `prpl learn`, `prpl build --profile` flamegraphs, and signed multi-platform release installers | `clap`, `clap_complete`, `inferno` (flamegraphs), `tracing-opentelemetry`, `cargo-dist` / Cosign | `S-TOOL-1..6`, `R-TOOL-1..11`, `R-OBS-4` |
| `formal/` | Dual-solver `Z3 + cvc5` + `Carcara` Alethe proof certificates (`P1`–`P5` + expanded core + whole-region spill), CBMC C11 runtime proofs, Alive2 IR checks, Quint cluster specs | `z3` (MIT), `cvc5` (BSD-3), `carcara` (Apache-2.0), `cbmc`, `alive2` (MIT), `quint` (Apache-2.0) | `S-VER-6`, `S-PRF-1`, `R-VER-2`, `B-PRF-1..2` |

---

## Risks / Trade-offs

- **[Risk] Semantic drift between Python prototype VM, Rust Tier-0 VM, and compiled backends** → **Mitigation:** Keep `prototype/PRPL-Draft-6-E2E-v7/PRPL/` frozen as P0 golden oracle; run automated differential testing (VM == C11 == Cranelift == LLVM == WASM) on every Merge Queue build and nightly `prpl-smith` fuzzing. Any 1-byte divergence fails CI.
- **[Risk] Stackless state-machine transform complexity with `defer`, `mem.limit`, `cap` cancellation, and recursion** → **Mitigation:** Model state-machine lowering explicitly in PIR with a structural PIR verifier pass, test under ASan/UBSan/TSan, and verify region cleanup & cancellation invariants in `Z3 + cvc5 + Carcara`, CBMC, and Quint.
- **[Risk] Mutation testing slowness across a multi-crate compiler** → **Mitigation:** Use `cargo mutants --in-diff --in-place` in `pre-push` (<10 min) and sharded `--shard k/n` sweeps in `scripts/verify_deep.sh`; auto-clean `mutants.out/` on exit; use compiled mutant-schemata (single compile) for PRPL user code `prpl mutate`.
- **[Risk] C11 undefined behavior in generated code or runtime allocators** → **Mitigation:** Ban signed overflow via checked arithmetic helpers trapping `F002`; verify `libprpl_rt` with CBMC, ASan, UBSan, TSan, MSan, `cppcheck`, and `clang-tidy`.
- **[Risk] Cross-compilation and reproducible build variance across Linux/macOS/Windows** → **Mitigation:** Bundle deterministic `zig cc` (MIT) + MIT `musl` sysroots, sort all compiler maps/sets deterministically, strip timestamps/build paths (`-ffile-prefix-map`), and verify dual-host SHA-256 identity in `scripts/verify_release.sh`.
- **[Risk] Spill-unit tail-latency spikes or dangling pointers** → **Mitigation:** Whole-region spill (`T-R`/`S-R`) eliminates internal pointer fixup by design, enforces sequential contiguous I/O, is formally proved via `Z3 + cvc5 + Carcara` P3, and is gated by simulated-clock and native p99/p99.9 pause budgets.
- **[Risk] Compile-time `@decorator` execution opening a build-time supply-chain/DoS vector** → **Mitigation:** Execute user decorators in a capability-free, step- and memory-bounded compile-time sandbox with zero filesystem, network, or FFI access.

---

## Migration Plan

Delivery follows seven strictly gated phases (**P0 → P7**), where Phase *N+1* does not begin until Phase *N* passes all exit checks:

```mermaid
flowchart LR
    P0["P0 Frozen Oracle\n(Python Prototype VM)"] --> D1["Day 1-2 Vertical Slice\nStandards, Hooks, Zero-Junk,\nWorking Native prpl Binary + README\n(STOP FOR USER REVIEW)"]
    D1 --> P1["P1 Full Frontend & Tier-0 VM\nPackages/Lock/Freeze/Auto-Version,\nLicenses (E052), prpl-stdlib, Fuzz"]
    P1 --> P2["P2 Full Compiler MVP & Proofs\nFull PIR, C11 Native (zig cc),\nVendored-Z3 prove, Carcara Alethe"]
    P2 --> P3["P3 Production Pure-C11 Runtime\nTree/Slab/CLOCK Spill, Coroutines,\nseccomp/Landlock, CBMC & Mull, Fast OTel"]
    P2 --> P4["P4 Ecosystem & GitHub Pages\nLSP, Grammars, E2E Docs/README,\nGitHub Pages + WASM Live-JIT Demo,\nDocker Web IDE, 1B-Model Bench"]
    P3 --> P5["P5 Multi-Target\nWASM/WASI, no_std Embedded (QEMU),\nRootless Containers"]
    P3 --> P6["P6 Speed & Interop\nprpl-opt + Alive2, SIMD,\nCranelift JIT/REPL, GPU SPIR-V/PTX,\nPython/Arrow/Parquet"]
    P5 --> P7["P7 Distributed & v1.0\n@stage Transport, Migration, Quint,\n3-Node Chaos, Signed Installers"]
    P6 --> P7
    P4 --> P7
```

1. **P0 (Current Baseline — Frozen Oracle)**: Retain `prototype/PRPL-Draft-6-E2E-v7/PRPL/` untouched as the reference oracle and conformance baseline.
2. **Day 1–2 Vertical Slice (Immediate Working Copy & Stop-for-Review Gate)**: Lock down all coding/plain-English standards, zero-junk workspace hygiene (`scripts/clean.sh`), issue-only repo governance, local `.githooks/` + `tests/hooks/`, and deliver a working compiled native Level 1 vertical slice (`prpl run`, `prpl build` via `zig cc`, `prpl fmt`, `prpl check --json`, `prpl test`, and E2E-autogenerated `README.md`) — **pause for hands-on user review** before scaling out the full language!
3. **P1 (Full Frontend, Packaging/Lock/Freeze/Licenses/Auto-Version, `prpl-stdlib` & Hardened Rust Tier-0 VM)**: Complete all Level 1–3 frontend/checker/expander passes, full package manager (`E049`–`E053`, `W002`/`W004`), 38 built-ins + 17 `std/*` modules, 100% P0 VM parity, simulated slab/whole-region CLOCK spill (`T-R`/`S-R`), multi-node simulator, `std/probe`, `--fuzz`, and `cargo-fuzz`/`prpl-smith`.
4. **P2 (Full Compiler MVP — PIR, C11 Native `zig cc`, Vendored-Z3 `prove`, `Z3+cvc5+Carcara` Proofs)**: Complete full PIR lowering, zero-alloc streaming `as`, C11 `Sync` + `prpl_task_hdr_t` state-machine emitters, deterministic `zig cc` cross-builds, vendored-Z3 SMT-LIB2 `prove`, and automated **Dual-Solver Z3 + cvc5 + Carcara Alethe** proofs for P1–P5 + expanded PRPL Core + whole-region spill.
5. **P3 (Real Pure-C11 Memory, Coroutine, Sandbox & Hardware-Speed OTel Runtime)**: Deliver production pure-MIT C11 `libprpl_rt` (`tree` + SIMD `slab`, whole-region CLOCK spill `T-R`/`S-R`, incremental compaction, zero-storage `mem.limit`, `Ring<T>`, MVCC `Board<T>`, per-package `NO_SPILL`/`isolated_arena`), stackless coroutine trampoline, `work_stealing`/`pinned` scheduler, Linux seccomp/Landlock sandboxing, **CBMC** C11 proofs, **Mull** mutation testing, hardware-speed OTel (`RDTSC`/SPSC rings) + `@span`, and `prpl build --profile` flame graphs.
6. **P4 (Developer, AI, GitHub Pages & WASM Live-JIT Ecosystem)**: Complete `prpl lsp`, single-source TextMate & tree-sitter grammars, full E2E-autogenerated `README.md`/books/man pages passing Vale & `--check`, `prpl sig`, static **GitHub Pages** site (docs + client-side WASM Live-JIT Web IDE previewable locally via `./scripts/dev_pages.sh`), Docker Compose Web IDE cutover (`./scripts/dev_ide.sh`), private registries + SemVer/signed `prpl publish`, 1B-model benchmark, and 5-learner study.
7. **P5 (WASM, Embedded & Container Targets)**: Deliver LLVM-backed WASM/WASI + browser builds, `no_std` embedded C11 profile (`fixed_slab`, ring-buffer telemetry, QEMU verified), and rootless minimal MIT container image builds with OS sandbox self-enforcement.
8. **P6 (Performance — Optimizer, SIMD, Cranelift JIT/REPL, GPU, Data Interop)**: Deliver `prpl-opt` passes validated by **Alive2**, SIMD array/`cap` vectorization, Cranelift Tier-1 JIT + `prpl repl`, `@gpu` SPIR-V/PTX backend, and Python/Arrow/Parquet interop.
9. **P7 (Distributed Cluster Runtime & v1.0 Release)**: Deliver `@stage` multi-tier transport (SHM → GPU link → SoftRoCE/RDMA → QUIC/TCP), `@checkpoint` / `prpl resume`, closed-value task migration across nodes, **Quint** protocol verification, 3-node chaos E2E certification, and Cosign-signed MIT multi-platform v1.0 installers & OCI toolchain images.

**Rollback Strategy:** Because the P0 Python VM and Rust Tier-0 VM remain intact and every backend adapter lives behind `prpl-backend`, any regressing backend or optimizer pass can be disabled via `--backend` / `pkg.toml` feature flag without breaking users or conformance parity.

---

## Resolved Architectural Decisions (Zero Open Questions)

Every architectural choice, toolchain dependency, and license boundary has been researched, license-verified, and locked up front so implementation proceeds with zero speculative spikes:

1. **Spill Unit (Locked: Whole-Region `T-R` & `S-R`):** Only whole paused-task regions and whole old blackboard version pages spill (`T-R` for `tree`, `S-R` for `slab`). Zero internal pointer fixup, sequential contiguous I/O, O(1) atomic owner-table state transition, and airtight automated `Z3 + cvc5 + Carcara` P3 proof. Single-slot spill (`T-S`/`S-S`) is rejected.
2. **Bundled Cross-Compilation Driver (Locked: `zig cc` — MIT):** Single MIT-licensed cross-compilation driver bundling Clang, LLD, MIT `musl`, and Linux/macOS/Windows/RISC-V 64/bare-metal sysroots (`-std=c11 -O3`, deterministic `SOURCE_DATE_EPOCH` + `-ffile-prefix-map`).
3. **Runtime Implementation & Verification (Locked: Pure MIT ISO C11 `libprpl_rt` + CBMC + Mull):** Zero Rust inside compiled PRPL user binaries; verified via **CBMC** (ISO C11 bit-precise bounded model checking), **Mull** (Apache-2.0 LLVM IR mutation testing ≥80%), `clang-tidy`, `cppcheck`, and ASan/UBSan/TSan/MSan. Compiler Rust crates enforce `#![deny(unsafe_code)]`.
4. **Fast Automated Formal Proofs (Locked: `Z3 + cvc5 + Carcara` + `CBMC` + `Alive2` + `Quint`):** Zero interactive tactic wrestling; every metatheory lemma is dual-solved in Z3 & cvc5 and its Alethe proof certificate is independently validated by **Carcara** (Rust, Apache-2.0) in seconds.
5. **Verified Permissive-Only Crate & Tool Matrix (Zero Copyleft):** `rowan` (MIT/Apache-2.0), `cranelift-codegen` (Apache-2.0 WITH LLVM-exception), `inkwell` (Apache-2.0), `rspirv` (Apache-2.0), `wasm-encoder` (Apache-2.0 WITH LLVM-exception), `tower-lsp` (MIT/Apache-2.0), `z3` + `z3-src` vendored (MIT), `cvc5` (BSD-3-Clause), `carcara` (Apache-2.0), `quint` (Apache-2.0), `pyo3`/`arrow-rs`/`parquet` (MIT/Apache-2.0), `Alive2` (MIT), `Vale` (MIT), `Mull` (Apache-2.0), `StrykerJS` (Apache-2.0).
6. **1B-Model Benchmark Baseline (Locked):** Pinned open-weights **`Qwen2.5-1.5B-Instruct`** and **`Llama-3.2-1B-Instruct`** (GGUF Q4_K_M) executed via **`llama.cpp` + `llguidance`** with `prpl.gbnf`, `llms.txt`, and `prpl check --json` against a deterministic 50-task corpus committed in `benchmarks/small_model_50/` (≥40/50 = 80% target per `S-PER-2`).
7. **Local-First Hygiene & Hardware Boundaries (Locked):** GitHub Actions & PRs disabled; Day 1–2 uses only lightweight host tools (Rust + `zig cc` + Vale + Gitleaks) while the heavy formal/multi-target container (`CBMC`/`Mull`/`Alive2`/`Quint`/`QEMU`/`Lavapipe`) is introduced only at Phase P2/P3 entry; all gates run locally via `.githooks/` + `scripts/verify_deep.sh` with automatic temp/cache cleanup (`scripts/clean.sh`); SPIR-V runs on Lavapipe, PTX validates via `ptxas`, RDMA runs on Linux SoftRoCE (`rxe`) + Docker 3-node chaos, and `no_std` embedded runs on QEMU.
8. **Language Semantics, Soundness & Compiled ABI (Locked):** Opaque `Data` boundary requiring `as T` (no silent `any` coercion), covariant immutable reads vs. strictly invariant `mut`/mutable containers (`E005`), full generic instantiation call stacks, order-independent most-specific overload dispatch (`E054`, zero silent overrides), canonical `(align DESC, name ASC)` C11 structural record layout + width-subtyping monomorphization/projection, automatic region-slot boxing for recursive types, Unicode scalar `len(text)` + `byte_len`, deterministic insertion-ordered `std/map` & `std/set`, O(1) region builders `std/buf` (`Buf<T>`, `ByteBuf` + zero-copy `freeze`), full bitwise ops in `std/bits`, portable CORE-MATH IEEE 754 `sqrt`/`pow`, and `Sync` stack-depth guard.


---

## 13. Pre-v1.0 9-Perspective Audit Hardening, Locked Syntax Ergonomics & 1 GB ≤ 14 MB Flagship Benchmark Architecture

Following a 9-perspective read-only audit (Systems/Compiler, Day-1 Developer, Non-Tech Proofreader/UX, Performance/OTel/Benchmark, GPU, Embedded `no_std`, WASM/Browser, Offensive Security/Threat Model, and Julian Vance — Chief Syntax & Ergonomics Architect), the following architectural contracts are locked prior to v1.0 delivery:

1. **Locked Pre-v1.0 Syntax & Ergonomics Vocabulary:**
   - **Unified ranges & slices:** `..` (half-open) and `..=` (inclusive) apply identically to `for` ranges (`for i in 1..=5`) and indexing slices (`arr[0..3]`, `arr[1..=2]`, `arr[-2..]`). `...` is reserved exclusively for spread, rest patterns, and variadic parameters.
   - **Pure raw backtick strings & iterable/streamable `text`:** Backticks (`` `...` ``) are pure raw strings (no `{expr}` interpolation, no `\` escapes); `"..."` and `"""..."""` provide interpolated single-line and multiline strings. `text` is natively iterable (`for ch in s`) and streamable (`s |> ...`, `s.chars()`, `s.lines()`, `s.chunks(n)`).
   - **Level 1 `enum` & unit-typed `mem.limit`:** `enum` + `if ... is` + `or` all work at Level 1. `mem.limit` accepts typed PRPL memory-unit literals (`14<MB>`, `64<MB>`) and supports trailing-block syntax (`mem.limit(14<MB>) { ... }`) alongside closure syntax.
   - **Single-source catalog:** `crates/prpl-stdlib` drives `prpl-check`, `prpl-vm`, `prpl-backend-c11`, `prpl-lsp`, and `docs/`, eliminating the 4-way vocabulary schism (`queue.ring`, `board.open`/`board.put`, `stats.stddev`, `text(x)`, `is_err(r)`) and pruning duplicate method synonyms (`xs.any`, `includes`, `flat`, `fold`, redundant method twins of properties).

2. **Unified Verified C11 Runtime & Scoped Arena Reclamation:**
   - `prpl build` / `prpl run` replace the leaking `g_prpl_allocs` linked list with O(1) scoped scratch arena reclamation (`prpl_arena_save` / `prpl_arena_rewind` over `_Alignas(16)` 64 KiB `prpl_tree` pages with value promotion for escaping results), link `libprpl_rt` policies (`tree`/`slab`/`fixed_slab`, `spill_policy = "forbid"` with volatile zero-wipe + `mlock`/`MADV_DONTDUMP`/`PR_SET_DUMPABLE=0`, `isolated_arena`, multithreaded `cap`), and apply hardened Linux Landlock + seccomp-bpf (with mandatory `AUDIT_ARCH` check and capability-driven `--allow-net`).

3. **Flagship 1 GB ≤ 14 MB Local + 2-Container Distributed `jq`-Alternative + OTel Architecture:**
   - **Primitives:** Lazy streaming `read_lines(path)` / `read_chunks(path, chunk_bytes)` + single-pass zero-DOM schema projection (`line as Schema` skipping unreferenced JSON keys) + `mem.rss_bytes()` + `now_ns()`.
   - **End-to-End OTel:** `@span("name")` lowered in PIR/C11/VM + `--otel [off|file|stream]` + `--otel-out <path>` + `cluster.toml` `[otel]` + W3C `traceparent` + 512 KiB incremental OTLP JSON streaming ring recording `trace_id`, `span_id`, `parent_span_id`, monotonic/wall timestamps, `node_id`, `transport`, `bytes_in`, `matches`, `rss_bytes`, `rss_peak_bytes`, and `arena_resets`.
   - **Native Multi-Container `@stage`:** Real persistent TCP `host:port` streaming (256 KiB line-aligned authenticated chunks carrying W3C `traceparent`) with `--serve-stage <name> --listen <host:port>` worker mode directly inside the compiled PRPL binary (zero Python wrapper).
   - **Kernel-Enforced Proof & Interactive Visualizer:** `benchmarks/jq_1gb/` compares `/usr/bin/jq` (DOM, NDJSON, `--stream`) against PRPL Local (`docker run --memory=14m --memory-swap=14m`) and PRPL 2-Container (`mem_limit: 14m` per rootless `FROM scratch` container), proving bit-identical output + unified `trace_id` OTel spans, and exporting real `benchmark_report.json` rendered interactively in `site/benchmarks.html` and the Playground's new OTel tab.

4. **Honest Target Scopes (Embedded, WASM, GPU, Cranelift):**
   - **Embedded (`--profile embedded`):** 32-bit-safe `uint64_t` realloc header, `_Alignas(8)` slab, `%zu` varargs fix, `_Noreturn` fault/exit traps, full re-run reset, static `TargetProfile::Embedded` enforcement, strict `audit_zero_syscalls` allowlist allowing HAL `extern fn`, and real bare-metal Cortex-M4/RV32 link + QEMU gate.
   - **WASM & Browser:** 32-bit-safe `wasm_freestanding.rs`, honest WASI Preview 2 component packaging (or explicit `wasm32-wasip1` naming where `wasm-tools` is absent), strict error-on-unsupported `wasm-lite` with `F002` + short-circuit `and`/`or` + fuel counter, Web Worker execution in Browser IDE (zero UI freeze), `wasm32`-safe `testing.tempdir()`, multi-file `files_json`, `LspServer` `didClose`, and `[profile.wasm-release]` size optimization.
   - **GPU (`@gpu fn`):** Honest v1.0 scope — preserve `is_gpu`, exhaustive `E022` + `std/gpu` `E015`, remove silent `2*x+1` fallback, fix SPIR-V `gid.x < n` bounds + PTX `%ctaid.x * %ntid.x + %tid.x` + `vkCmdPipelineBarrier`, emit validated `.spv`/`.ptx` for verified kernels (including `saxpy`) via `prpl build --backend gpu` + transparent CPU fallback; defer live Vulkan/CUDA host runtime dispatch to v1.1.
   - **Cranelift:** Honest v1.0 scope under `#![forbid(unsafe_code)]` — AOT object inspection + stateful interactive `prpl repl` (with prompt, banner, and non-replaying incremental state).
