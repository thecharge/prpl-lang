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
