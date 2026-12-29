# Specification: Compiler Frontend And Pir

## Purpose

Define how the compiler parses, checks, and lowers PRPL programs.

## Requirements

### Requirement: Canonical lexical and syntactic compliance with prpl.gbnf
The compiler frontend SHALL lex UTF-8 `.prpl` source files using longest-match tokenization, enforce the 27 reserved keywords (`S-LEX-3`), reject semicolons and chained comparisons (`S-SYN-4`, `S-SYN-9`), and parse into a lossless concrete syntax tree (CST) and typed AST whose canonical formatting matches `prpl.gbnf` (`S-SYN-1`, `S-SYN-2`).

#### Scenario: Canonical source accepted without format warnings
- **WHEN** a `.prpl` file conforms strictly to `prpl.gbnf`
- **THEN** the parser produces an AST with zero syntax errors and `prpl fmt --check` exits with code 0

#### Scenario: Non-canonical spacing accepted with format guidance
- **WHEN** a syntactically valid `.prpl` file uses non-canonical spacing (`S-SYN-3`)
- **THEN** the compiler parses the file and emits a diagnostic advising `prpl fmt`, while `prpl fmt --check` exits non-zero

#### Scenario: Reserved keyword or semicolon rejected
- **WHEN** source code uses a reserved keyword as an identifier or includes a semicolon
- **THEN** the frontend emits error `E001` with file, line, cause, and a plain-English fix of 20 words or fewer (`S-DOC-3`, `S-DIA-1`)

### Requirement: Progressive three-level feature gating and diagnostic isolation
The frontend SHALL enforce Levels 1 (Script), 2 (App), and 3 (System) per `S-LVL-1` through `S-LVL-4`, defaulting scripts without `pkg.toml` to Level 1 and reading package level from `pkg.toml`.

#### Scenario: Higher-level feature used in lower-level program
- **WHEN** a Level 1 script uses a Level 2 feature (e.g., `cap`, `enum`, `prove`) or a Level 3 feature (e.g., `@pack`, `extern fn`, `@gpu`)
- **THEN** the checker emits error `E030` naming the required level without exposing higher-level jargon in unrelated lower-level diagnostics

### Requirement: Complete static type, unit, shape, and narrowing analysis
The static checker SHALL assign a type to every expression before any code executes or compiles (`S-CHK-1` through `S-CHK-8`), checking dead paths and uncalled functions, enforcing strict numeric separation (`E009`, `E010`), structural records (`S-TYP-6`), nominal layout-decorated records (`S-TYP-7`), optionals (`E005`), unchecked `T or E` results (`E006`), exhaustive enum narrowing (`E008`), compile-time physical units (`E012`, `S-TYP-28..31`), static array shapes and NumPy broadcasting (`S-TYP-32..35`), generic type/value parameter specialization (`S-TYP-14..16`), and `any()` restriction to `test`/`prove` blocks (`S-CHK-8`).

#### Scenario: Type error detected on dead code path without execution
- **WHEN** an uncalled function mixes `int` and `float` or divides `int / int`
- **THEN** `prpl check` and `prpl build` fail with `E010` or `E009` and exit code 3 before code generation or execution

#### Scenario: Exhaustive enum and error narrowing via if-is
- **WHEN** a function handles every variant of an enum or error type in departing `if x is ...` branches
- **THEN** the checker narrows `x` to the remaining type after each branch and permits omitting a trailing `return` (`S-CTL-5`, `S-CTL-6`)

#### Scenario: Compile-time physical unit erasure
- **WHEN** an expression computes `distance / time` with `float<m>` and `float<s>`
- **THEN** the checker infers `float<m/s>`, rejects mismatched unit addition with `E012`, and lowers units to plain IEEE 754 `f64` in PIR with zero runtime overhead (`S-TYP-31`)

### Requirement: Compile-time taint, security, capability, and compliance gates
The frontend SHALL statically enforce compliance gates (`format`, `max_fn_lines`, `max_complexity`, `max_nesting`, `mutation`, `taint`, `secrets`, `weak_crypto`, `capabilities`, `max_escape_hatches`) with `"off"`, `"warn"`, or `"error"` modes per `S-CMP-1..6`, `S-SEC-1..5`, and `S-PKG-26..29`, and SHALL emit structured AST metadata (`S-TOOL-3`).

#### Scenario: Tainted data reaches sink despite `as` validation
- **WHEN** a value from `http.get` or `read` passes through `as User` and flows into `db.query`, `os.exec`, file write path, or HTML output
- **THEN** taint persists across `as` (`S-TYP-27`) and the checker emits error `E016` unless cleared by an explicit sanitizer (`db.query_with`, `os.run`, `fs.safe_path`, `html.escape`)

#### Scenario: Escape hatch budget and mandatory reasons
- **WHEN** a package uses `@allow_mutation`, `@allow_unsafe`, or `@ignore_metric` beyond `max_escape_hatches` or attempts to bypass `secrets`/`weak_crypto`
- **THEN** the checker emits `E019` (or `E035`/`E036` with no escape hatch permitted) and records all escape hatch reasons in `prpl ast --json` and `prpl sec`

### Requirement: Concurrency, memory-boundary, and loop-allocation static safety
The frontend SHALL statically reject writes or `mut` passes to outer bindings inside `cap` loops (`E004`, `S-CON-4`), enforce memory boundaries (`mem.limit`) around growable work (`cap`, generators, recursion) in zero-storage mode (`E046`, `S-MEM-20`), require explicit type annotations on `board.open` and `queue.ring` (`E047`, `S-MEM-14`, `S-MEM-22`), reject non-fixed-size `Ring<T>` elements (`E048`), warn on outer `let mut` container replacement in loops (`W003`, `S-MEM-23`), and statically infer which functions can suspend (`S-EXE-3`).

#### Scenario: Unbounded growth in zero-storage mode rejected statically
- **WHEN** `cluster.toml` sets `spill = "none"` with a `budget` and `main` calls a recursive function, generator, or `cap` loop outside `mem.limit`
- **THEN** `prpl check` and `prpl build` fail with error `E046` naming the offending call chain

#### Scenario: GPU kernel purity check
- **WHEN** a `@gpu fn` allocates heap memory, performs I/O, suspends, or recurses
- **THEN** the checker rejects it with error `E022` (`S-L3-5`)

### Requirement: Compile-time decorator expansion, monomorphization, and typed PIR lowering
The compiler SHALL execute user `@decorator` functions at compile time with zero residual runtime closure (`S-DEC-5`), enforce `@idempotent` on retrying decorators (`E021`, `S-DEC-7`), monomorphize generic types and functions per distinct type/value parameter instantiation (`S-TYP-16`, `S-FN-4`), tree-shake unreachable declarations (`S-TOOL-6`), and lower the validated program into a typed, region-annotated, SSA-based **PRPL Intermediate Representation (PIR)** preserving regions, scopes, `defer` edges, wait points, taint labels, layout attributes, and proved/asserted bounds facts.

#### Scenario: Zero-closure user decorator expansion
- **WHEN** `@retry(3)` decorates an `@idempotent` function
- **THEN** the compile-time evaluator specializes the wrapper directly into PIR so no heap closure object is allocated at runtime

#### Scenario: Single-pass zero-extra-allocation validator lowering
- **WHEN** `raw as T` lowers to PIR for JSON, CSV, or line-delimited data (`S-TYP-25`, `S-TYP-26`)
- **THEN** PIR emits a specialized single-pass streaming parser/validator for `T` that allocates only the resulting validated value and returns structured `ValidationError` field paths on failure

### Requirement: Order-independent overload resolution, canonical record layouts, and recursive/union/closure PIR ABI
The frontend and PIR lowering SHALL resolve all language-level layout and dispatch ambiguities deterministically without file-order dependence (`S-PKG-1`):
- **No silent overrides & order-independent overload dispatch (`E054`):** Duplicate functions with identical first-parameter types in one package SHALL fail with `E054`. Overloaded calls (`S-FN-5`) SHALL resolve by most-specific match (exact concrete type > narrower structural record > generic type parameter); ambiguous ties SHALL fail with `E054` regardless of file order.
- **Canonical structural record layout & width subtyping:** Non-`@pack`/`@align` structural records SHALL sort fields canonically by `(alignment DESC, name ASC)` so structurally equal records compile to bit-identical C structs (`S-TYP-6`, `S-TYP-7`). Width subtyping (`{ age, name }` passed as `{ name }`) SHALL either monomorphize on the caller's concrete layout (zero copy) or emit a stack-projected view at non-generic ABI boundaries. `@pack`/`@align` records SHALL preserve exact declared field order.
- **Recursive types, tagged unions, optionals, and function values:** Recursive records and enums SHALL automatically box recursive edges into 32/64-bit region slot pointers (`S-MEM-13`); `T?` over pointer/slot types SHALL apply null-niche `0` encoding (zero extra bytes); unions `A | B` SHALL lower to `{ uint8_t tag; union { ... } }`; function values `fn(T): R` SHALL lower to uniform 2-word fat pointers `{ fn_or_step_ptr, env_slot }`.
- **Unambiguous UTF-8 `text` & `as` scalar vs. structured parsing:** `len(text)` and `text(lo, hi)` SHALL count Unicode scalar values (`byte_len(text)` counts UTF-8 bytes); `text as T` SHALL validate scalar/numeric conversions while structured parsing uses format-tagged `read(path)` or explicit `json.parse` / `csv.parse` (`Data`).
- **End-to-end type soundness (`Data`, `mut` invariance, and generic diagnostics):** External untyped inputs SHALL have the opaque type `Data`, which MUST pass through `as T` before use (no unconstrained silent `any` coercion; `any()` remains restricted to `test`/`prove` blocks per `S-CHK-8`). Immutable values and fixed references SHALL be covariant in structural fields and refinement ranges, while `mut` parameters and mutable containers (`Ring<T>`, `Board<T>`, `Map<K, V>`, `Set<T>`, `Buf<T>`) SHALL be strictly invariant in `T` (`E005` on variance mismatch). Template errors (`E002`/`E005`) inside monomorphized generics SHALL include the full instantiation call stack.

#### Scenario: Opaque Data and mutable variance violations rejected statically
- **WHEN** code passes raw `Data` from `read` into an `int` parameter without `as`, or passes `mut small: int(0, 10)[]` to a parameter expecting `mut wide: int(0, 100)[]`
- **THEN** `prpl check` fails statically with error `E005` preventing any runtime type or refinement violation

#### Scenario: Order-independent overload dispatch rejects duplicate or ambiguous definitions
- **WHEN** two files in a package define `fn show(x: int)` twice, or two structural overloads match a call equally specifically
- **THEN** `prpl check` fails with error `E054` regardless of file ordering

#### Scenario: Structurally equal records with different field order share identical C layout
- **WHEN** `{ age: int, name: text }` is passed to a function expecting `{ name: text, age: int }` or `{ name: text }`
- **THEN** canonical layout sorting and width-subtyping projection produce safe, deterministic C11 code with zero offset mismatch

#### Scenario: Recursive enum lowers cleanly without infinite C struct size
- **WHEN** a program declares `enum Expr { Lit(int), Add(Expr, Expr) }` and compiles via C11
- **THEN** PIR automatically boxes recursive payload fields into region slot pointers and executes identically to `prpl-vm`


### Requirement: Unified range/slice syntax, raw backtick strings, iterable/streamable text, Level 1 enums, and typed mem.limit blocks
The frontend, checker, VM, PIR, formatter, and LSP SHALL implement the locked pre-v1.0 syntax and ergonomics vocabulary:
- **Unified range and slice operators (`..` / `..=`):** Both `for` ranges (`for i in 1..=5`) and list/text slices (`arr[0..3]`, `arr[1..=2]`, `arr[-2..]`, `arr[..3]`) SHALL use `..` (half-open) and `..=` (inclusive). The `...` token SHALL be reserved strictly for spread (`[...xs]`), rest patterns (`[head, ...tail]`), and variadic parameters (`...args`), retiring the non-uniform `arr[1...2]` slice form.
- **Pure raw backtick strings & iterable/streamable `text`:** Backtick literals (`` `...` ``) SHALL be pure raw strings with zero `{expr}` interpolation and zero backslash escape processing (only `"..."` and `"""..."""` interpolate `{expr}` and process escapes). Values of type `text` SHALL be natively iterable (`for ch in s { ... }`) and streamable (`s |> filter(...) |> map(...)`, `s.chars()`, `s.lines()`, `s.chunks(n)`).
- **Level 1 `enum` support:** `enum` declarations and `if x is Variant(...)` narrowing SHALL be enabled starting at Level 1 so `enum`, `if ... is`, and `or` form a single cohesive Day-1 error and data model.
- **Typed unit `mem.limit` with trailing-block syntax:** `mem.limit` SHALL accept typed PRPL memory-unit literals (`64<MB>`, `14<MB>`, `1_000_000<B>`) as well as integer byte counts, SHALL statically reject unparseable or non-byte limits instead of falling back silently, and SHALL support both trailing-block syntax (`mem.limit(14<MB>) { ... }`) and closure syntax (`mem.limit(14<MB>, () => ...)`).
- **Bounded parser & hardened static security gates:** The lexer and recursive-descent parser SHALL enforce hard input-size, token-count, and nesting-depth bounds (`E001`) with linear-time lookahead. `prpl build` SHALL execute the exact same full static check pipeline as `prpl check` and `prpl run` (level gates, taint `E016` across all expressions/containers/loops/helper returns with sink-specific sanitizers, secrets `E035`, weak crypto `E036`, exhaustive `@gpu` purity `E022` including `@gpu export fn`, memory boundaries `E046`/`E049`, and package graph `E015`/`E033`/`E052`).

#### Scenario: Raw backtick string preserves literal braces and backslashes while text iterates and streams
- **WHEN** a program writes ``let raw = `{"key": "\n{not_interp}"}` `` and iterates `for ch in raw` or pipelines `raw |> take(5)`
- **THEN** `raw` retains literal `{`, `}`, and `\n` bytes verbatim and iterates/streams its Unicode scalar characters identically in VM and C11

#### Scenario: mem.limit trailing block with unit literal enforces 14 MB cap
- **WHEN** a program wraps work in `let out = mem.limit(14<MB>) { scan(path) } or exit "OOM"`
- **THEN** the parser, checker, VM, PIR, and C11 backend accept the unit literal and trailing block, enforcing the exact 14 MiB boundary

#### Scenario: Unified ranges and Level 1 enums compile without E030
- **WHEN** a Level 1 script declares `enum Status { Ok, Fail }` and uses `for i in 1..=5` and `arr[1..=3]`
- **THEN** `prpl check`, `prpl fmt`, `prpl run`, and `prpl build` accept all three constructs cleanly with zero errors

#### Scenario: Taint laundering and impure @gpu export fn rejected by prpl build
- **WHEN** a program launders tainted input through a list/record/slice/`for`-loop/`html.escape` into `db.query`, or annotates `@gpu export fn bad()` with heap/IO/recursion
- **THEN** both `prpl check` and `prpl build` fail statically with `E016` or `E022`

---

### Requirement: Mutable reassignment and pre-bundle security checking across all CLI commands
`prpl-check` SHALL reject invalid mutable reassignments (including compound `+=`/`-=` type and physical unit mismatches) and SHALL enforce package private visibility (`E002`), capabilities (`E015`), and taint (`E016`) before bundling/caching across all CLI commands (`check`, `sec`, `run --vm`, `run`, `test`, `build`, `lsp`).

#### Scenario: Invalid mutable unit reassignment rejected statically
- **WHEN** a program binds `mut d: float<m> = 1.0<m>` and executes `d += 2.0<s>`
- **THEN** `prpl check`, `prpl run`, and `prpl build` all reject the program with `E012` before code generation

---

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

---

### Requirement: Package and callback resolution
The compiler and VM SHALL resolve a typed callback parameter ahead of a global function of the same name.
They SHALL preserve private function bindings throughout a packaged ternary expression.

#### Scenario: Resolve all three operands
- **WHEN** an imported function calls private helpers in the condition and both arms of a ternary
- **THEN** functions of the same names in the importing program cannot replace those private calls
- **AND** direct calls in the importer still resolve locally

#### Scenario: Call the local parameter
- **WHEN** a callback parameter has a different signature from a global function with the same name
- **THEN** direct calls in that scope use the parameter signature for argument checking and invoke its bound value
- **AND** a separate function called from that scope continues to resolve its own bindings

### Requirement: Literal keys and precise values
The frontend SHALL accept quoted, computed and identifier keys with one canonical identity.
It SHALL preserve text, integer and Boolean literal types through narrowing and validation.

#### Scenario: Access the same field
- **WHEN** a record declares ``[`test`]: int`` and a quoted hyphenated key
- **THEN** dot and bracket reads of test agree, and the hyphenated key works through bracket access

#### Scenario: Reject conflicting declarations
- **WHEN** the same key appears twice under different spellings or depends on a runtime call
- **THEN** the compiler identifies the duplicate or nonconstant key before lowering
- **AND** removing the offending declaration restores compilation

#### Scenario: Discriminate variants
- **WHEN** a union uses literal tags for successful and failed results
- **THEN** checking the tag exposes the matching fields and rejects access to the other variant
- **AND** typed JSON validation rejects an unknown tag with its exact field path

### Requirement: TypeScript-compatible index signatures
Every matching property SHALL satisfy its index signature regardless of declaration order.
Known fields SHALL keep narrower types. Unchecked dictionary reads SHALL include absence.

#### Scenario: Reject a conflicting named field
- **WHEN** a type has both `[k: text]: int` and `` `key_name`: `value` ``
- **THEN** checking fails at the label and identifies the incompatible index
- **AND** swapping the declarations gives the same error

#### Scenario: Widen or isolate
- **WHEN** a union index permits integers and the literal `value`, or counters occupy a nested integer dictionary
- **THEN** both corrected examples in the design compile
- **AND** the named label retains its exact type and a different label fails

#### Scenario: Check dynamic access
- **WHEN** a caller reads an arbitrary key from the widened Test example
- **THEN** the result includes absence and the index value union
- **AND** writing 8 directly to `key_name` fails during checking

#### Scenario: Write through a text variable
- **WHEN** a caller assigns 8 through a dynamic text key on the widened Test example
- **THEN** the assignment satisfies the index during checking
- **AND** selecting `key_name` at runtime rejects the write and preserves its previous value
- **AND** selecting `retries` succeeds and stores 8

#### Scenario: Keep constraints at boundaries
- **WHEN** a spread, intersection, alias, conversion or typed file introduces a field incompatible with the index
- **THEN** validation identifies the exact field and keeps the previous value intact
- **AND** a valid record round-trips with its indexed fields through both memory engines

### Requirement: Mapped types and indexed access
PRPL SHALL derive record shapes from finite domains, enum keys, text and keyof projections.
Mapped bodies SHALL follow TypeScript's separation from ordinary property declarations.

#### Scenario: Create a complete map
- **WHEN** Counts maps the three Status literals in the design to integers
- **THEN** all three entries are required and an unexpected fresh literal key fails
- **AND** the corrected map and its partial update produce waiting equal to 2

#### Scenario: Preserve and modify fields
- **WHEN** a mapping uses `keyof T`, `T[k]`, optionality, readonly modifiers and key remapping
- **THEN** each projected value retains its constraints, and prefixed keys appear in completion
- **AND** adding or removing a modifier affects only the projected view
- **AND** a missing patch field leaves the original intact and a present invalid null fails

#### Scenario: Separate mapped and fixed members
- **WHEN** a mapped type also declares an ordinary member, or a reader writes `[k in some text]`
- **THEN** the diagnostic shows an index signature and a separate mapped type with composition
- **AND** the corrected finite intersection type checks

#### Scenario: Keep array grammar
- **WHEN** a package uses lists, fixed dimensions, symbolic dimensions and type-index projections together
- **THEN** both parsers and the formatter preserve every meaning and source location
- **AND** ambiguous binders and recursive expansion fail within the configured resource bounds

### Requirement: Boolean word disjunction and recovery
For plain Boolean operands, infix `or` SHALL have the precedence, associativity and lazy semantics of `||`.
Optional and result values SHALL keep fallback based on the declared domain.

#### Scenario: Short circuit
- **WHEN** a false left operand precedes true, or a true left operand precedes a failing call
- **THEN** the result is true in both cases and the failing call never executes
- **AND** a required right operand executes exactly once and both branches undergo type checking

#### Scenario: Preserve grouping
- **WHEN** a Boolean expression mixes word disjunction, `||`, `&&`, a ternary, pipelines and parentheses
- **THEN** substituting symbolic disjunction for each Boolean word yields identical results and effect counts

#### Scenario: Preserve optional false
- **WHEN** a declared optional Boolean defaults to true
- **THEN** present false stays false and absent becomes true
- **AND** a successfully returned false also survives error recovery

#### Scenario: Keep non-Boolean forms
- **WHEN** a program uses result declarations, `or return`, `or exit`, `or skip` or `or stop`
- **THEN** each original action retains its control flow
- **AND** ambiguous operands receive a diagnostic and an explicit resolution

### Requirement: Integer bitwise expressions
The language SHALL expose AND, OR, XOR, complement, left shift, arithmetic right shift and logical right shift.
It SHALL preserve power, library operations and the type grammar.

#### Scenario: Compute masks
- **WHEN** the operator examples in the design execute
- **THEN** each result matches its independent expected integer on every supported engine
- **AND** exponentiation remains right-associative and `2 ^ 3` remains 8

#### Scenario: Check boundaries
- **WHEN** a signed 64-bit shift uses 0, 63, 64 or a negative count
- **THEN** 0 and 63 produce defined results, while invalid counts fail consistently before shifting
- **AND** a subsequent valid call succeeds and a Boolean operand fails type checking

#### Scenario: Resolve overlapping tokens
- **WHEN** source contains type unions, intersections, nested generic closers, pipelines, comparisons and bitwise expressions
- **THEN** parsing and format round-trips preserve the documented precedence and existing meanings

### Requirement: Calls preserve declared input and output types
The compiler SHALL check declared types, default values, callbacks, payloads, all return paths and ignored errors. A fallible value SHALL require handling before use as its success type. Dynamic typed boundaries SHALL validate their input. The compiler SHALL distinguish declared any from unresolved inference and retain diagnostic source identity.

#### Scenario: Reject an unhandled conversion
- **WHEN** a program reduces mapped values that include an unchecked conversion
- **THEN** checking diagnoses the unhandled error at the use
- **AND** a dynamic invalid item cannot reach unboxed arithmetic

#### Scenario: Write back mutable values
- **WHEN** a mutable record is passed to a mutable parameter with or without the call-site marker
- **THEN** changes reach the original binding and independent copies retain their old values
- **AND** an immutable argument fails checking

#### Scenario: Resolve an imported type mismatch
- **WHEN** the bad return is on the fifth line of an imported file
- **THEN** each consumer reports the original path and line even if the entry point has only one line

### Requirement: Collection expressions preserve their declared meaning
The language SHALL apply numeric operations element by element, concatenate by spread, limit heterogeneous literals to explicit any element contexts and enforce compatible fallback types. Optional comparisons SHALL require a prior guard except when testing null. Statement loops SHALL yield into the enclosing collector and ordered capped loops SHALL honor stop.

#### Scenario: Combine two lists
- **WHEN** the operands are `[1, 2]` and `[3, 4]`
- **THEN** addition produces `[4, 6]` and a spread of the two produces `[1, 2, 3, 4]`

#### Scenario: Stop before the sixth result
- **WHEN** an ordered comprehension stops before yielding index five at cap two
- **THEN** the result contains exactly indices zero through four and no later effect occurs

#### Scenario: Remove stale refinements
- **WHEN** a nested statement can reset a narrowed optional to null
- **THEN** comparison to a non-null value after the join requires another guard

### Requirement: Productive types and bounded calls
The compiler SHALL reject alias cycles, obligatory recursive values without a finite constructor and validators re-entering the same input. It SHALL preserve productive recursion, emit matching signatures before calls, keep value snapshots acyclic and report excessive non-tail recursion as a located fault. Simple mutually recursive tail calls SHALL execute with bounded stack.

#### Scenario: Check a tree
- **WHEN** a recursive reference is guarded by a list, optional or terminating enum choice
- **THEN** a finite instance validates and malformed children are rejected
- **AND** replacing all terminating paths with mandatory recursion gives a checker error with a repair

#### Scenario: Run mutual calls
- **WHEN** two simple functions call each other in tail position three million times
- **THEN** the VM and each native optimization mode return the expected value with bounded stack
- **AND** a non-tail infinite call fails normally and reports the original source

### Requirement: Safe source transformation
PRPL SHALL preserve unit expressions when formatting, validate the result before writing and diagnose excessive expression depth during parsing.

#### Scenario: Format a unit power
- **WHEN** the formatter receives a quantity with a reciprocal squared unit
- **THEN** the formatted program parses, retains the same meaning and formats identically a second time
- **AND** any failed output validation leaves the source unchanged

#### Scenario: Handle deep source
- **WHEN** an expression contains twenty thousand consecutive binary additions
- **THEN** CLI and editor paths produce a source diagnostic without aborting or overwriting input

### Requirement: Hypergraph incremental compilation with early cutoff and pass profiling
The PRPL compiler SHALL index user PRPL modules, declarations, branches, calls, contracts, types, PIR functions, SMT proof obligations and codegen units directly into the exact same 3-table UUID hypergraph (`nodes(id TEXT, key BLOB)`, `edges(id TEXT, samples, total_ns)`, `incidence(edge_id, node_id, position)`). PRPL linting, complexity and coding-guide checks, security and taint analysis, batched mutation selection and iterative red-green early-cutoff compilation SHALL execute as queries over this hypergraph, SHALL bind cached artifacts to `sha256(current_exe())`, SHALL match `PRPL_NO_CACHE=1` identically, and SHALL record real per-pass `(samples, total_ns)`.

#### Scenario: Early cutoff and query-driven checks inside PRPL
- **WHEN** a PRPL function body is edited without changing its expanded signature, contract, capabilities or generic instantiations
- **THEN** lint, complexity, security and type queries re-evaluate only the affected hyperedges and callers remain green without re-proving unchanged SMT obligations
- **AND** per-pass `(samples, total_ns)` profiles are recorded in `edges`

#### Scenario: Invalidate on compiler identity change and verify parity
- **WHEN** the compiler executable digest changes or `PRPL_NO_CACHE=1` is set
- **THEN** cached compiler hyperedges are not reused
- **AND** iterative output matches fresh uncached diagnostics, stdout, stderr and exit status identically
