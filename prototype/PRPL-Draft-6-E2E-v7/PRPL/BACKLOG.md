# PRPL Backlog and Delivery Plan

This file answers four questions. Where does PRPL stand? What did the proof of concept leave out? What comes next, in what order? How will each part be proven?

Every item has a requirement ID from `REQUIREMENTS.md` and an acceptance check. An item is done only when its check runs in `check_all.sh`.

## 1. Verdict

PRPL is a working proof of concept of the language. It is not yet a systems language.

| Part | State | Evidence |
|---|---|---|
| Language design, grammar, levels | Done | 254 rules, two grammar engines agree |
| Static type checker | Done in the VM. It finds type errors in code that never runs. | 145 conformance tests, 17 dead-path cases, a 130-row unit table |
| Checker: names, taint, gates, levels | Done in the VM | Conformance tests |
| Testing in PRPL: cases, factories, snapshots, mocks, tiers, e2e | Done in the VM | The book's shop chapter and conformance tests |
| Mutation exclusions with reasons | Done | Comment, decorator, and pkg.toml forms |
| Settings in `cluster.toml` | Done in the VM: backend per package, hints, scheduler, budget report, telemetry | Conformance tests |
| Semantics | Done in the VM | The VM runs every example and both books |
| Core proofs | Done for a small core | 54 lemmas and 5 controls in Z3 |
| Docs from tests | Done | Two books, rebuilt and checked on every run |
| Coverage, mutation, tree shaking | Done for PRPL code and for the VM | `quality/REPORT.md` |
| Native compiler | Not started | None |
| Real memory runtime | Not started. The VM only counts bytes. | None |
| Distribution | Only a simulated node failure | `--fail-stage` |
| GPU, SIMD, optimizer, JIT | Not started | None |
| Language server and web IDE | Done in Docker Compose | 17 browser steps in headless Chrome |
| Zero-storage memory errors | Done in the VM, as decided in section 12.1 | Conformance tests, the book |

## 2. What the proof of concept dropped, and how it comes back

These items were in your v0.1 or v0.2 files. Draft 6 left them out. That was a mistake. Each one is now a backlog item.

| From | Item | Backlog |
|---|---|---|
| v0.2 | Tasks spill to NVMe under memory pressure (the Spilled state) | B-MEM-2 |
| v0.2 | Slot states EMPTY, LIVE, PINNED, SPILLED, with control bytes and a SIMD probe | B-MEM-1 |
| v0.2 | `scheduler = "work_stealing"` or `"pinned"`, and `cores = [...]` | B-DST-1 |
| v0.2 | Tasks migrate across nodes | B-DST-2 |
| v0.2 | `prpl sig`: package signatures under 2,000 tokens | B-TOOL-4 |
| v0.2 | REPL and Python interop | B-BLD-6, B-TOOL-7 |
| v0.2 | CSV, Parquet, and Arrow schemas | B-TOOL-7 |
| v0.1 | `prpl test --fuzz` | B-TST-2 |
| v0.1 | `prpl build --profile` with flame graphs | B-OBS-4 |
| v0.1 | Pipeline stream fusion | B-BLD-4 |

## 3. Delivery phases

Each phase ends with a release that someone can use. A phase does not start until the one before it passes all its checks.

```mermaid
graph LR
    P0["P0 Proof of concept<br/>done"] --> P1["P1 Harden the VM<br/>memory and distribution sim"]
    P1 --> P2["P2 Compiler MVP<br/>C11, native CPU"]
    P2 --> P3["P3 Runtime<br/>slab, spill, scheduler"]
    P2 --> P4["P4 Tools<br/>LSP, highlight, playground"]
    P3 --> P5["P5 Targets<br/>WASM, embedded, container"]
    P3 --> P6["P6 Speed<br/>SIMD, optimizer, JIT, GPU"]
    P5 --> P7["P7 Cluster<br/>transport, migration"]
    P6 --> P7
```

| Phase | Goal | Exit check |
|---|---|---|
| P1 | The VM simulates spill, zero storage, compaction, and several nodes. | New conformance tests pass. Tail-latency tests pass in the simulated clock. |
| P2 | `prpl build` makes a native binary through C11. | Every conformance test and both books give the same output in the VM and the binary. |
| P3 | Real slab and tree allocators, spill, and the scheduler. | Memory tests pass on Linux. Peak memory matches the VM model within 10%. |
| P4 | Language server, grammars, man pages, playground. | Editor tests pass. The playground runs every book recipe. |
| P5 | WASM, embedded, and container targets. | The conformance suite passes on each target that has an OS. |
| P6 | SIMD, optimizer, JIT, GPU. | Same output as the VM. Benchmarks meet their budgets. |
| P7 | Real cluster runs. | A three-node test survives a lost node with typed errors. |

## 4. The key idea: the VM is the oracle

The VM is the reference meaning of PRPL. Every other engine must agree with it.

- A compiled binary, a JIT, and a WASM build run the same conformance suite and the same books.
- Their output MUST match the VM output byte for byte.
- An optimization that changes output is a bug, even if it is faster.
- Mutation testing on the compiler then shows whether the suite can catch a broken optimization.

```mermaid
graph TD
    S["PRPL source"] --> VM["VM: reference meaning"]
    S --> C["Compiler: C11, WASM, GPU"]
    S --> J["JIT"]
    VM --> O1["output A"]
    C --> O2["output B"]
    J --> O3["output C"]
    O1 --> D{"A = B = C?"}
    O2 --> D
    O3 --> D
    D -->|"no"| F["the build fails"]
```

## 5. Compiler design

The pipeline keeps the v0.1 plan and adds the new passes.

```mermaid
graph LR
    A["source"] --> B["lexer and parser"]
    B --> C["AST passes:<br/>fmt, metrics, taint, sec, shake"]
    C --> D["type checker and monomorphizer"]
    D --> E["PIR: typed IR with regions"]
    E --> F["optimizer"]
    F --> G1["C11: native and embedded"]
    F --> G2["WASM"]
    F --> G3["SPIR-V and PTX: GPU"]
    F --> G4["SMT-LIB: prove"]
    F --> G5["JIT tier"]
```

- **PIR** is one typed IR. It keeps regions, tasks, and taint labels. Every backend reads PIR.
- **C11 first.** Your v0.1 and v0.2 both chose C. C runs on every CPU and on embedded boards.
- **Cross builds** come from one machine. A bundled clang and libc can build every native target.
- **One binary.** The output links statically by default. It needs no runtime on the target.

### 5.1 Optimizations

Each optimization names the fact that makes it safe.

| Optimization | Why it is safe | Item |
|---|---|---|
| Inline small functions | Calls have no hidden effects | B-BLD-4 |
| Values on the stack | Escape analysis: the value never leaves its function | B-BLD-4 |
| Remove bounds checks | A proved or asserted fact covers the index | B-BLD-4 |
| Pipeline fusion | `map`, `filter`, and `take` have no side effects | B-BLD-4 |
| SIMD for array math | Array math is element by element | B-BLD-3 |
| SIMD for pure `cap` loops | Rounds share nothing, by rule S-CON-4 | B-BLD-3 |
| Tree shaking | `prpl shake` already finds dead code | Done |
| Constant folding | Values without `mut` never change | B-BLD-4 |

### 5.2 JIT and REPL

PRPL is strictly typed, so a JIT is simpler than in a dynamic language. It needs no guesses about types.

- **Tier 0** is an interpreter, like this VM. It starts at once.
- **Tier 1** compiles a hot function fast, with few optimizations.
- **Tier 2** is the full optimizer. It is the same code that `prpl build` uses.
- The REPL runs on Tier 0 and Tier 1. Science users get quick answers and fast loops.

## 6. Memory with cold storage

Your v0.2 had a Spilled state. Your new point adds least-recently-used order. Together they give four temperatures.

```mermaid
stateDiagram-v2
    [*] --> Hot: allocate
    Hot --> Warm: not touched for one sweep
    Warm --> Hot: touched
    Warm --> Cold: memory pressure
    Cold --> Hot: touched, read back from disk
    Hot --> [*]: scope ends, freed in one step
    Pinned --> [*]: freed by its owner
```

- **Hot** slots were touched since the last sweep. A reference bit in the control byte records each touch.
- **Warm** slots were not touched for one sweep. A SIMD scan over the control bytes finds them fast.
- **Cold** slots live on disk. The control byte says SPILLED. A touch reads them back.
- **Pinned** slots never move or spill. GPU and C buffers are pinned.
- Only whole regions move. Pointers are 32-bit offsets inside a region, so a region moves without fixing pointers.

The order of eviction is an approximation of least-recently-used, called CLOCK. It needs one bit per slot and no lists.

### 6.1 What may go cold

| Data | May spill | Why |
|---|---|---|
| A paused task | Yes | It is a closed value: state, region, and hashes |
| Old blackboard versions | Yes | No new task can see them |
| A running task's region | No | It would stall the task on every touch |
| Pinned memory | No | Hardware or C code holds the address |

### 6.2 Zero-storage mode

`spill = "none"` in `cluster.toml` means memory never goes to disk. Containers, embedded boards, and secret data need this.

- Under pressure, a `cap` loop first runs fewer rounds at once.
- If memory is still short, a new task waits for memory.
- If no task can move forward, the program faults with a new fault, F007.

### 6.3 Compaction and tail latency

Compaction moves live regions together to close gaps. It runs in small steps with a pause budget.

- Tests run a workload and record every pause.
- A test fails when the 99th or 99.9th percentile pause is above its budget.
- The VM runs these tests on its simulated clock, so the result is the same on every machine.

## 7. Observability: OpenTelemetry inside

```mermaid
graph LR
    subgraph Compiler
        P1["a span per pass"] --> X1["OTLP exporter"]
    end
    subgraph Binary
        T["tasks and cap rounds"] --> X2["exporter"]
        IO["I/O and stages"] --> X2
        M["memory: regions, spill, slots"] --> X2
        U["user spans from @span"] --> X2
    end
    X1 --> B["collector or file"]
    X2 --> B
```

- **In the compiler:** each pass is a span, with time and memory. `prpl build --otel` sends them.
- **In every binary:** tasks, `cap` rounds, I/O, stage calls, and memory events are spans or metrics.
- **Context moves with work.** A stage call carries the trace ID to the next node.
- **Zero cost when off.** Each probe point compiles to a no-op until `[telemetry]` turns it on.
- **Your own telemetry:** a built-in `@span("name")` decorator. A user decorator can add attributes. `[telemetry] exporter = "pkg/fn"` names your own exporter.
- **Embedded targets** keep spans in a ring buffer in memory.

### 7.1 Compute probes in tests

A probe counts work. A test can then set a budget, so a slow change fails the build.

```prpl
use "std/probe"

test "sorting 1000 items stays cheap" {
    let items = make_items(1_000)
    let p = probe.start()
    let sorted = sort(items)
    let used = probe.stop(p)
    assert(used.steps < 40_000, "sorting got slower")
    assert(used.bytes < 64_000, "sorting uses more memory")
}
```

In the VM, steps are exact and the same on every machine. In a binary, the probe counts instructions and bytes.

## 8. Targets: native everywhere

| Target | Backend | Memory | Spill | Threads | Telemetry |
|---|---|---|---|---|---|
| Linux, macOS, Windows on x86-64 and ARM64 | C11 | tree, slab, auto | disk or none | yes | OTLP |
| RISC-V 64 Linux | C11 | tree, slab, auto | disk or none | yes | OTLP |
| WASM with WASI | C11 to wasm32 | tree | none | one, or WASI threads | stdout or OTLP over HTTP |
| WASM in a browser | C11 to wasm32 | tree | none | one, or web workers | console |
| Embedded, no OS | C11 | fixed slab | none | no | ring buffer |
| Rootless container | native binary in a small image | any | none by default | yes | OTLP |
| GPU kernels | SPIR-V or PTX | no heap | none | GPU threads | host side only |

The binary can act like a container. On Linux it can enforce `[capabilities]` from `pkg.toml` with seccomp and Landlock. A package without `net` then cannot open a socket, even through C code.

## 9. Tools for people and for models

| Tool | Built from | Item |
|---|---|---|
| Language server | `check --json`, `ast --json`, `fix` patches, `kb.json` for hover text | B-TOOL-1 |
| TextMate grammar | Generated from `prpl.gbnf` | B-TOOL-2 |
| tree-sitter grammar | Generated from `prpl.gbnf` | B-TOOL-2 |
| Man pages and `prpl help` | Generated from the end-to-end doc tests | B-TOOL-3 |
| `prpl sig` | Package signatures under 2,000 tokens, for models | B-TOOL-4 |
| `llms.txt`, `kb.json`, GBNF | Exist now | Done |
| Playground | The VM in WASM, the two books, and the reference | B-TOOL-5 |

The grammar is the single source. Highlighters and the language server follow it, so they cannot drift.

The playground shows each book page with a Run button. The recipe runs in the browser and must print the page's output.

## 10. Testing strategy

Every layer of tests also writes docs. A test with a `@doc` path, or a VM case with a docstring, becomes a page.

```mermaid
graph TD
    U["unit tests"] --> K["the book: an ordered tree of pages"]
    I["integration tests"] --> K
    E["end-to-end tests"] --> K
    K --> C{"prpl doc --check"}
    M["mutation tests"] --> Q["quality report"]
    CV["coverage"] --> Q
    P["proofs"] --> Q
    D["VM-versus-binary diff"] --> Q
```

| Gate | PRPL code | The VM itself |
|---|---|---|
| Unit, integration, end-to-end tests | `test` blocks in `_test.prpl` files | `vm/tests/` |
| Docs from tests | `prpl doc` | `vm/tests/run.py` |
| Coverage | `prpl test --coverage` | coverage.py over every suite |
| Mutation tests | `prpl mutate` | `quality/mutate_vm.py` |
| SAST | `prpl sec` | bandit |
| AST and dead code | `prpl ast`, `prpl shake` | vulture |
| Formatting | `prpl fmt --check` | `ruff format --check` |
| Lint | the gates in `pkg.toml` | `ruff check` |
| Proofs | `prpl prove` | Z3 lemmas in `proofs/` |

## 11. Backlog

Sizes: S is up to a week. M is up to a month. L is up to three months. XL is longer.

| Item | Work | Requirement | Size | Phase | Acceptance check |
|---|---|---|---|---|---|
| B-MEM-1 | Slot states and control bytes in the VM model | R-MEM-9 | M | P1 | Tests read slot states with `prpl profile --slots` |
| B-MEM-2 | Spill in CLOCK order, and read back on touch | R-MEM-10 | M | P1 | A program larger than its memory budget gives the same output |
| B-MEM-3 | Done: zero-storage mode, `mem.limit`, MemoryError, E046, and F008 | R-MEM-11 | S | P1 | `pkgs/zero_storage*` conformance tests |
| B-MEM-4 | Compaction with a pause budget | R-MEM-12 | M | P1 | Tail-latency tests pass on the simulated clock |
| B-DST-1 | Done: scheduler settings, work stealing, pinned, cores | R-DST-1 | S | P1 | Two conformance cases give the same output and different schedules |
| B-DST-2 | Simulated nodes, links, and faults | R-DST-3 | M | P1 | Lost-node and split-network tests give typed errors |
| B-DST-3 | Task migration between nodes | R-DST-2 | L | P7 | A paused task resumes on another node with the same result |
| B-BLD-1 | Compiler MVP: PIR and C11 for native CPUs | R-BLD-1, R-EXE-1 | XL | P2 | VM and binary outputs match on every test |
| B-BLD-2 | WASM, embedded, and container targets | R-BLD-2, R-BLD-3, R-BLD-4 | L | P5 | The suite passes on each target |
| B-BLD-3 | SIMD | R-BLD-5 | L | P6 | Same output. A benchmark shows the speedup. |
| B-BLD-4 | Optimizer passes from section 5.1 | R-BLD-6 | L | P6 | Same output. Compiler mutation score of 80% or more. |
| B-BLD-5 | Reproducible builds | R-BLD-8 | S | P2 | Two builds give the same SHA-256 |
| B-BLD-6 | JIT tiers and the REPL | R-BLD-7 | XL | P6 | Same output as the VM on every test |
| B-OBS-1 | OpenTelemetry in the compiler | R-OBS-1 | S | P2 | A build exports one span per pass |
| B-OBS-2 | OpenTelemetry in binaries, zero cost when off | R-OBS-2 | M | P3 | Spans for tasks and rounds. No slowdown when off. |
| B-OBS-3 | `@span` and custom exporters | R-OBS-3 | S | P3 | A test exporter receives the user's span |
| B-OBS-4 | Profiles and flame graphs | R-OBS-4 | M | P3 | `prpl build --profile` writes a flame graph |
| B-TST-1 | `std/probe` compute probes | R-TST-7 | S | P1 | The probe test in section 7.1 passes in the VM |
| B-TST-2 | Fuzzing from types | R-TST-8 | M | P1 | `--fuzz` finds a planted bug |
| B-TOOL-1 | Language server | R-TOOL-8 | L | P4 | Editor protocol tests pass |
| B-TOOL-2 | TextMate and tree-sitter grammars | R-TOOL-9 | S | P4 | Both parse every code block in the docs |
| B-TOOL-3 | Man pages from end-to-end doc tests | R-TOOL-10 | S | P4 | `man prpl-run` matches its test page |
| B-TOOL-4 | `prpl sig` | R-TOOL-11 | S | P4 | Signatures stay under 2,000 tokens |
| B-TOOL-5 | Playground | R-TOOL-12 | M | P4 | Every book recipe runs in the browser with the same output |
| B-TOOL-6 | Done: `any()` only in tests and proofs, checked statically | R-TST-2 | S | P1 | `tst_factory_static.prpl` |
| B-TOOL-7 | Python interop and Parquet and Arrow | R-TOOL-13 | L | P6 | A notebook reads PRPL results |
| B-PRF-1 | Port the proofs to Lean | R-VER-2 | L | P2 | Lean checks P1 to P5 |
| B-PRF-2 | Grow the proved core: functions, records, loops | R-VER-2 | L | P2 | P1 and P5 cover the new forms |
| B-PER-1 | The 5-learner study | R-PER-1 | S | P4 | Four of five learners finish the 2-hour task |
| B-PER-2 | The 1B-model benchmark | R-PER-2 | S | P4 | The model passes 80% of the 50 tasks |

## 12. Your decisions, and what follows from each

### 12.1 Zero storage: a typed error that code must handle

Decided and built. When memory runs out and nothing may go to disk, the program gets `MemoryError.Full(needed, limit)`. Code must handle it with `or` or `is`. Rules S-MEM-17 to S-MEM-21 describe it.

You approved this design:

- A **memory boundary** is a call to `mem.limit(bytes, f)`. It returns `T or MemoryError`.
- Each `cap` round and each generator is also a boundary. Its region is freed in one step, and its `defer` lines run.
- In zero-storage mode, the checker requires a boundary around work that can grow: `cap` loops, generators, and recursion. Otherwise the result is a new error, E042.
- Proof P3 already shows that freeing a region in one step is safe. A new lemma must show the same for an early exit.

### 12.2 Compiler: a facade with backend adapters

Decided: no single backend. A facade takes PIR and hands it to adapters. You can switch adapters per target and add new ones later.

```mermaid
graph LR
    S["source"] --> F["front end: parse, check, PIR"]
    F --> A{"backend facade"}
    A --> C1["C11 adapter"]
    A --> C2["LLVM adapter"]
    A --> C3["SPIR-V and PTX adapter"]
    A --> C4["embedded C adapter"]
    A --> C5["WASM adapter"]
    A --> C6["future adapters"]
```

- Each adapter declares its capabilities: threads, heap, spill, GPU, and the number types it supports.
- `[build] backend = "c11"` in `pkg.toml` picks one. `cluster.toml` can pick one per stage.
- **One gate for every adapter:** the conformance suite and both books give the VM's output, byte for byte. A mutation run on the adapter has a published score.
- An adapter that fails its gate cannot be the default.

### 12.3 Playground: now, with a real IDE

Done in this round, as a Docker Compose stack. The VM is unchanged. See `ide/README.md`.

### 12.4 Telemetry: off by default

Decided. The modes are `off`, `file`, and `stream`.

- `stream` sends to an input without blocking: a bounded queue in memory, and a counter of dropped events.
- Exporters are adapters behind one interface, like the compiler backends. OTLP, a file, and a test exporter come first.

### 12.5 Spill unit: decided by experiment and proof

Decided: test, load, stress, and prove, then pick the best option for each memory backend.

| | Spill whole regions | Spill single slots |
|---|---|---|
| tree backend | option T-R | option T-S |
| slab backend | option S-R | option S-S |

- **Model:** the VM simulates all four options with one interface.
- **Workloads:** steady load, bursts, a working set larger than memory, and long runs for tail latency.
- **Metrics:** throughput, peak memory, bytes written, read-back time, and pause times at the 50th, 99th, and 99.9th percentiles.
- **Proofs:** for each option, Z3 shows no use after free and no pointer to a moved slot. Slot spill also needs a proof that pointer fixes are complete.
- **Rule:** for each backend, the winner is the proven-safe option with the best 99.9th percentile pause within its memory budget.

### 12.6 Decided: the type of blackboard values

A board keeps values of one type: `let cache: Board<int> = board.open("cache")`. Then `put` checks its value, and `get` gives `int?`. The type comes from the `let`, because `board.open<int>(` would look like a comparison with `<`. Without a type, the error is E047.

### 12.7 Decided: `let mut` in a loop under regions

S-MEM-5 says a value stored in an older scope lives in that scope. A region frees nothing before its scope ends. So this loop keeps all 500 old records until the function ends:

```prpl
let mut s = start
for i in 0..500 {
    s = step(s)
}
```

`examples/05_science.prpl` shows it: its peak went from 80 KB to 100 KB once the VM followed S-MEM-5. Two options:

- **A:** a value of fixed size, such as a record of numbers, is overwritten in place. Only lists and text grow the region.
- **B:** keep the rule. The checker warns when a `let mut` in an older scope gets a new list or record in a loop.

You chose B, with a queue. Warning W003 marks the loop. Its fix points to `std/queue`: a ring with a fixed number of slots, each paid for once (S-MEM-22, S-MEM-23). `examples/05_science.prpl` now keeps its spring state in a ring of one slot. Its peak is back to 80 KB.

## 13. Backlog changes from these decisions

| Item | Change |
|---|---|
| B-TOOL-1 | Language server: diagnostics, completion, hover, definition, outline, and quick fixes are done. Rename and formatting remain. |
| B-TOOL-5 | Done as the web IDE in Docker Compose, with the real VM and the language server. |
| B-MEM-3 | Now a typed `MemoryError`, with the boundary design in section 12.1. |
| B-MEM-5 | New: the four-option spill experiment and its proofs, from section 12.5. Size L, phase P1. |
| B-ARCH-1 | New: the backend facade and adapter interface, from section 12.2. Size M, phase P2, before B-BLD-1. |
| B-OBS-2 | Telemetry modes `off`, `file`, and `stream` work in the VM. Exporter adapters for OTLP remain. |
| B-CHK-1 | Raise the mutation score of the type checker further. A sample of 60 changes went from 62% to 72% killed, with the new code included. |
| B-CHK-2 | Done: typed boards, `Board<T>`, as decided in section 12.6. |
| B-MEM-6 | Done: warning W003 and the ring queue `std/queue`, as decided in section 12.7. |
