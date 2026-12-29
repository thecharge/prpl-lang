## ADDED Requirements

### Requirement: Persistent Read-Write Hypergraph Compiler Incrementals
`crates/prpl-query` MUST hydrate and persist red-green query memos (including input digests and CAS payload references) in the 3-table UUIDv7 SQLite hypergraph, and compiler passes (`prpl-expand`, `prpl-check`, `prpl-pir`, `prpl-opt`, `prpl-backend-smt`, `prpl-backend-c11`, `prpl-backend-llvm`) MUST evaluate through `QueryDb` with early cutoff.

#### Scenario: Unchanged SMT obligation skips Z3 across processes
- **WHEN** `prpl prove` runs twice in separate processes on an unchanged contract with the same compiler binary
- **THEN** the second invocation hydrates the prior `eval_smt_obligation` result from SQLite (`GreenHit`) without invoking Z3

### Requirement: Bundled PIR Mutant Schemata in `prpl mutate`
`prpl-test/src/mutate.rs` MUST use `prpl-pir/src/schemata.rs` (`PRPL_MUTANT_ID`) to compile a PRPL package once per mutation campaign and execute only dirty mutants tracked in the SQLite hypergraph.

#### Scenario: Single-build PRPL mutation execution
- **WHEN** `prpl mutate` runs on a PRPL package with multiple mutable sites
- **THEN** the package lowers and compiles once with `PRPL_MUTANT_ID` schemata instead of re-parsing and re-running from scratch per mutant

### Requirement: Streaming Bounded Process Execution in `std/os`
`std/os` (VM and C11 native runtime) MUST support streaming child stdout/stderr without unbounded heap buffering, arbitrary argument counts beyond 256, separate stderr handling, and active process-group timeout cancellation for `prpl-task --sla`.

#### Scenario: Long-running task streams output and honors active SLA cancellation
- **WHEN** `prpl-task --sla 5` runs a task that prints progress continuously and exceeds 5 seconds
- **THEN** output streams live with bounded memory and the process group is terminated at 5 seconds with a non-zero exit code

### Requirement: Safe Explicit Infinite Loops Across All Backends
`for { ... }` (`ForKind::Forever`) and `for cond { ... }` (`ForKind::While`) MUST type-check `cond: bool`, forbid `ForKind::Forever` in `@gpu`, run in $O(1)$ per-iteration memory across VM, C11 (value, coroutine, and `PRPL_EMBEDDED_NO_STD`), and LLVM/WASM, avoid artificial `1_000_000` step/fuel traps on `prpl run`, and lower cleanly in `prpl-backend-smt` (reporting `PROVED` or `BOUNDED`, never `UNKNOWN`) and `prpl-backend-cranelift`.

#### Scenario: Infinite loop runs past 1M iterations in O(1) memory on VM and C11
- **WHEN** a program executes `for { ... }` for `1_200_000` iterations allocating temporary strings/records per iteration before exiting via `stop`
- **THEN** `prpl run --vm` and `prpl run` (native C11, value and coroutine) both complete with exit code `0` (no `F006` step fault) and flat $O(1)$ peak memory

#### Scenario: SMT prover handles `for { ... }` with `stop` without returning `UNKNOWN`
- **WHEN** `prpl prove` verifies a function containing `for { ... if cond { stop } }`
- **THEN** `prpl-backend-smt` returns `PROVED` when exit is guaranteed within `@bound(n)` and `BOUNDED` (never `UNKNOWN`) when the loop can exceed `@bound(n)`

### Requirement: Bit-Exact IEEE-754 Float Parity and Deterministic Stripped WASM
Native C11 and LLVM builds MUST pass `-ffp-contract=off` by default to prevent silent FMA contraction drift against VM and WASM on iterative float loops, and LLVM WASM builds MUST pass `-Os -Wl,--strip-all -ffile-prefix-map` for compact, path-independent `.wasm` output.

#### Scenario: 200k-iteration float loop matches bit-for-bit across VM, C11, and WASM
- **WHEN** a 200,000-iteration floating-point recurrence runs on VM, native C11, and `wasm32-wasip1`
- **THEN** all three backends emit byte-identical floating-point output and two WASM builds produce identical SHA-256 digests

### Requirement: O(1) List Indexing and Non-Copying Lookup Across VM and C11
List indexing (`xs[expr]`, `xs[0]`, `xs[i % n]`, `xs[-1]`, `m[i][j]`), list metadata/method reads (`xs.len`, `xs.get(i)`, `len(xs)`), and `search.*` on compact-packed C11 lists MUST execute without $O(n)$ list cloning or per-call $O(n)$ unpacking.

#### Scenario: One million indexed lookups in large lists scale as O(1) per lookup
- **WHEN** a program executes `1_000_000` computed-index lookups (`xs[i % len]`) on a 1,000-item list and a 100,000-item list in both VM and native C11 (including `search.binary` on compact-packed integer lists)
- **THEN** per-lookup latency stays constant ($O(1)$ indexing / $O(\log n)$ binary search) with zero $O(n)$ per-lookup cloning or arena unpacking

### Requirement: Level 3 Soundness Propagates Optionality on Nullable Reads and C11 Unboxes Checked
Per `S-TYP-12`, `crates/prpl-check/src/soundness` MUST propagate `SoundTy::Optional(FieldT)` through nullable record field and index reads (`r.x`, `r[\`x\`]`, `xs[0]`), preserve `SoundTy::Null`, and reject unknown scalar member access (`(1).foo`, `null.x`) with `E005`, while C11 unboxed bridges (`unbox_argument`) MUST fault `F003` on tag mismatch instead of silently coercing `null` to `0`.

#### Scenario: Nullable record field access rejects non-optional uses with E005 while preserving `or` and narrowing
- **WHEN** a Level 3 program uses `r.x` or `r[\`x\`]` on `r: R?` in `let x: int = r.x`, `inc(r.x)`, or `fn read(r: R?): int { return r.x }`
- **THEN** `prpl check --level 3` rejects every non-optional use with `E005`, while `r.x or 0`, `let x: int? = r.x`, and narrowed `if r != null { inc(r.x) }` pass and match across VM and C11 (and dynamic `inc(null)` faults `F003` on both VM and C11 instead of printing `1`)

### Requirement: O(1) Managed-Memory Streaming Generator Parity Between VM and C11
A streaming generator yielding from a range (`for i in 0..n { yield i }`) consumed by a `for x in gen(n)` loop or bounded by `take(k)` (`gen(1_000_000_000) |> take(5) |> collect()`) MUST execute in $O(1)$ / $O(k)$ managed memory on both VM and native C11 without charging an upfront $O(n)$ list-comprehension collection allocation, while list comprehensions (`let xs = for i in 0..n { yield i }`) continue to enforce the upfront budget check.

#### Scenario: Summing 10,000 generated integers and taking 5 from 1B succeed under a 64 KB budget on VM and C11
- **WHEN** a program sums `10_000` integers from `fn nums(n: int): yield int { for i in 0..n { yield i } }` or runs `nums(1000000000) |> take(5) |> collect()` inside `mem.limit(64<KB>, ...)`
- **THEN** both `prpl run --vm` and native C11 complete with exit code `0` and identical output (`49995000` and `[0, 1, 2, 3, 4]`), while `let xs = for i in 0..10000 { yield i }` inside `mem.limit(64<KB>, ...)` still fails with `MemoryError`

### Requirement: C11 Discard Bindings (`let _ =`) Compile Cleanly in All Scopes
Multiple `let _ = <expr>` bindings in the same loop, function body, `if` branch, or top-level block MUST emit side-effecting `(void)(expr);` statements without declaring duplicate `prpl_v__` or `prpl_uv__` C variables.

#### Scenario: Two `let _ =` statements in one loop compile and run on C11
- **WHEN** a program contains two `let _ = tick(i)` lines inside the same loop (in both scalar `emit_sync` and unboxed `emit_val/unboxed` functions)
- **THEN** native C11 compiles cleanly with zero redefinition errors and executes both expressions in order

### Requirement: `map.set` Loops Retain O(|m|) Memory Across Millions of Updates
Repeated `m = map.set(m, k, v)` updates over a bounded key set in a loop MUST reclaim per-iteration temporary key/value buffers in C11 and keep VM `mem.used()` accounting $O(|m|)$ rather than growing linearly with iteration count.

#### Scenario: Two million `map.set` updates over a bounded key set stay in flat memory
- **WHEN** a program executes `2_000_000` iterations of `m = map.set(m, \`k{i % 64}\`, i)` (both inline key and `let k = ...` form)
- **THEN** native C11 RSS and VM `mem.used()` both stay flat ($O(|m|)$, well under `2<MB>`, instead of `133 MB`)

### Requirement: Browser `prpl prove` Never Labels Bounded Trials as Formal Proofs
`crates/prpl-wasm-web` MUST report bounded randomized browser trials as `BOUNDED_PASS` with `"proof_kind": "bounded_sampling"`, `"sampled_pass": N`, and `"proved": 0`, reserving `PROVED` exclusively for native Z3 SMT verification.

#### Scenario: Browser proof runner reports `BOUNDED_PASS` and `proved: 0`
- **WHEN** the browser WASM runner executes a `prove` block that passes 32 randomized trials
- **THEN** stdout contains `BOUNDED_PASS` (never `PROVED`) and the JSON response reports `"proved": 0`, `"sampled_pass": 1`, and `"proof_kind": "bounded_sampling"`

### Requirement: Fixed-Width `u64` Literal Ergonomics, Mutable Type/Unit Soundness, and Level 3 Lint-vs-Safety Separation
`prpl-syntax`/`prpl-check` MUST support width-aware `u64` decimal literals up to `18446744073709551615` and exact decimal-text `as u64` parsing, reject invalid mutable reassignments and compound unit updates (`=`, `+=`, `-=`, `*=`, `/=`) with `E010`/`E012`, separate non-waivable safety diagnostics from configurable readability lints (`E017`) via a Level 3 profile, and allow valid Level 3 `ring` and `board` operations without false `E018` errors.

#### Scenario: `u64` max decimal literal and mutable type/unit checks match across VM and C11
- **WHEN** a program parses `18446744073709551615` (and `"18446744073709551615" as u64`) or attempts `let mut x: int = 1; x = "no"` / `let mut a: float<m> = 1.0<m>; a += 2.0<s>`
- **THEN** `u64` max round-trips identically on VM and C11 without `E001` or truncation, and invalid mutable writes/compound updates fail `prpl check` with `E010`/`E012`

### Requirement: Accurate C11 Fault Line Numbers, Bounded Allocators, and Non-Silent I/O / Float Conversion Parity
Native C11 runtime faults (`F002`, `F003`, `F005`, `F006`) MUST report exact `.prpl` source line numbers (never `line 0`), `runtime/c11/prpl_slab.c` MUST reserve budget via eviction before reloading paused regions, `runtime/c11/prpl_tree.c` MUST cap warm free pages across resets, `read_lines`/`read_chunks` MUST propagate file-open/read I/O errors, and invalid text→float conversions MUST fail identically on VM and C11.

#### Scenario: Native C11 faults, slab/tree bounds, and missing-file I/O match VM semantics
- **WHEN** native C11 triggers `F002`/`F003`/`F005`/`F006`, runs `10,000` tree batch resets or `100,000` 256-byte slab reload cycles, or opens a nonexistent file in `read_lines`
- **THEN** faults report exact `.prpl` line numbers, slab live bytes stay `<= 256` and tree retained pages plateau, and missing-file `read_lines` fails non-zero instead of returning 0 rows

