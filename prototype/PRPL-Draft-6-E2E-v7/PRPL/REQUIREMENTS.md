# PRPL Master Requirements

This list is the source of truth. Every spec rule, proof, and test points to an ID here. The traceability report checks that every ID is covered.

Sources: **v0.1** = your first spec. **v0.2** = your second spec. **Chat** = a decision you made in this conversation.

## Principles and people

| ID | Requirement | Source |
|---|---|---|
| R-GEN-1 | Small surface: about 25 to 30 keywords. No classes, no inheritance, no `async` or `await`. | v0.1, Chat |
| R-GEN-2 | Zero garbage collection. No hidden allocations. | v0.1 |
| R-GEN-3 | Strictly typed. No implicit numeric conversion. | v0.1 |
| R-GEN-4 | Motto: intuition follows form, form follows function. Plain words over symbols. | v0.2 |
| R-GEN-5 | One way to do each thing. | Chat |
| R-GEN-6 | Three levels: Script, App, System. A lower level never shows higher-level words. | v0.2 |
| R-PER-1 | The learner understands the basics in 15 minutes and builds something in 2 hours. | Chat |
| R-PER-2 | A 1B-class model writes correct code from a short reference. | Chat |
| R-PER-3 | A scientist gets correct, repeatable numbers on a laptop and on a cluster. | Chat |
| R-DOC-1 | All docs and error messages use Simplified Technical English, 20 words or fewer per sentence. | Chat |
| R-DOC-2 | The spec is normative: numbered rules a team can implement without questions. | Chat |

## Syntax

| ID | Requirement | Source |
|---|---|---|
| R-SYN-1 | One statement per line. No semicolons. Braces mark blocks. | v0.2 |
| R-SYN-2 | Canonical form. The published grammar accepts only `prpl fmt` output. | Chat |
| R-SYN-3 | A published GBNF grammar for constrained decoding. | v0.2 |
| R-SYN-4 | `let` is the only way to declare. Values never change by default. | Chat |
| R-SYN-5 | `let mut` declares a changeable value. | v0.1, Chat |
| R-SYN-6 | `if` is the only way to choose. `is` looks inside enums and unions. No `match`, no `switch`. | v0.1, Chat |
| R-SYN-7 | `for` is the only loop: each item, each item with `cap`, while a condition, forever. | v0.1, Chat |
| R-SYN-8 | `skip` goes to the next item. `stop` leaves the loop. `exit` ends the program. | Chat |
| R-SYN-9 | Explicit `return`. | v0.2 |
| R-SYN-10 | Text interpolation with `{ }`. | v0.2 |
| R-SYN-11 | Destructuring and spread, as in TypeScript. Rest parameters. | Chat |
| R-SYN-12 | Pipelines with `\|>`: `a \|> f(b)` means `f(a, b)`. | v0.1 |

## Types and validation

| ID | Requirement | Source |
|---|---|---|
| R-TYP-1 | Primitives: `int`, `float`, `text`, `bytes`, `bool`, `void`, and sized numbers at Level 3. | v0.1, v0.2 |
| R-TYP-2 | Structural records that compile to flat C structs. | v0.1 |
| R-TYP-3 | Unions, intersections, enums with data, lists, fixed arrays. | v0.1 |
| R-TYP-4 | Optionals: `field?: T`, `param?: T`, `T?`. They must be checked before use. | v0.1 |
| R-TYP-5 | Generic types with type parameters and value parameters, such as `Money<"EUR">`. | v0.1, Chat |
| R-TYP-6 | Limits on types, such as `int(0, 150)` and `text(1, 50, "message")`. | v0.1, v0.2 |
| R-TYP-7 | Custom checks: `check(x => condition, "message")`. | v0.1 |
| R-TYP-8 | Types are validators. `as` checks outside data with zero extra allocation. | v0.1, v0.2 |
| R-TYP-9 | Units of measure, checked at compile time. | v0.2 |
| R-TYP-10 | Arrays with shapes and NumPy slices. | v0.2 |

## Functions, decorators, errors

| ID | Requirement | Source |
|---|---|---|
| R-FN-1 | Functions with `fn`, typed parameters, optional parameters, defaults. | v0.1 |
| R-FN-2 | Arguments pass by fixed reference. Small values pass in registers. | v0.1 |
| R-FN-3 | Short functions `x => expr`. They copy captured values and cannot change them. | Chat |
| R-FN-4 | Generic functions are specialized at compile time. No traits. | Chat |
| R-DEC-1 | Built-in decorators: `@pack`, `@align`, `@gpu`, `@stage`, `@allow_mutation`, `@allow_unsafe`, `@ignore_metric`, `@pin`, `@memory`, `@checkpoint`, `@isolate`, `@no_suspend`, `@idempotent`. | v0.1, v0.2 |
| R-DEC-2 | User decorators run at compile time and add no run-time closure. | v0.1 |
| R-ERR-1 | Fallible functions return `T or E`. Errors are typed enums. | v0.2 |
| R-ERR-2 | The `or` word: default, `return`, `return E`, `exit`, `skip`, `stop`. | v0.2, Chat |
| R-ERR-3 | Every error must be handled. | v0.1 |
| R-ERR-4 | `defer` runs in reverse order on every exit. | v0.1 |
| R-ERR-5 | `assert` narrows types and faults when false. | v0.1 |

## Concurrency and streams

| ID | Requirement | Source |
|---|---|---|
| R-CON-1 | Every function can wait. No function coloring. | v0.1 |
| R-CON-2 | `for x in items cap N` runs up to N items at once. `cap auto` lets the runtime choose. | v0.1, Chat |
| R-CON-3 | Structured concurrency: the loop joins all items. An error cancels the others and runs their `defer` lines. | v0.1 |
| R-CON-4 | A `cap` loop cannot change outside `mut` values. | v0.2 |
| R-CON-5 | Parallel sums give the same result on any number of cores. | v0.2 |
| R-STR-1 | Generators with `yield`. | v0.1 |
| R-STR-2 | A `for` loop used as a value collects its `yield` values. | v0.2 |
| R-STR-3 | Streams are pull-based with backpressure and constant memory. | v0.1 |

## Packages

| ID | Requirement | Source |
|---|---|---|
| R-PKG-1 | One folder is one package. Files in a folder share one namespace. | v0.1 |
| R-PKG-2 | Flat `use "path"`, then `name.item`. No header files. | v0.1 |
| R-PKG-3 | Private by default. `export` makes a name public. | v0.1, v0.2 |
| R-PKG-4 | No circular imports. | v0.1 |
| R-PKG-5 | Package names come from `pkg.toml` only. Code never renames a package. | Chat |
| R-PKG-6 | Name collisions are fixed once in `pkg.toml`. | Chat |
| R-PKG-7 | Two major versions of one package can live in one build. | Chat |
| R-PKG-8 | Version choice is deterministic. A lock file stores hashes. | Chat |
| R-PKG-9 | Remote packages from a registry, git, or a path. Private registries. | Chat |
| R-PKG-10 | Workspaces for monorepos with one lock file. | Chat |
| R-PKG-11 | Tests in separate `_test.prpl` files. | Chat |
| R-PKG-12 | Capabilities per package, checked at compile time. | Chat |

## Memory and execution

| ID | Requirement | Source |
|---|---|---|
| R-MEM-1 | Three tiers: stack, regions, manual. | v0.1 |
| R-MEM-2 | Each task owns a region. Scopes free their memory in one step. | v0.1, v0.2 |
| R-MEM-3 | References point outward only. No use after free. | v0.2 |
| R-MEM-4 | Results move outward without a copy. | v0.2 |
| R-MEM-5 | Tree and slab backends with the same rules, chosen by a setting. | Chat |
| R-MEM-6 | The blackboard holds long-lived shared data with versions. | v0.2 |
| R-MEM-7 | Memory settings belong to the whole program. Values cross packages freely. | Chat |
| R-MEM-8 | Layout is part of a type. Packed types never convert silently. | Chat |
| R-EXE-1 | Stackless state machines and a trampoline. | v0.2 |
| R-EXE-2 | Paused tasks can move to disk. Checkpoints can resume them. | v0.2 |
| R-EXE-3 | Topology lives only in `cluster.toml`. | v0.1 |

## Level 3

| ID | Requirement | Source |
|---|---|---|
| R-L3-1 | `@pack`, `@align`, `sizeof`, `offsetof`, checked indexes. | v0.1 |
| R-L3-2 | `extern fn` C calls with no extra cost. | v0.1 |
| R-L3-3 | GPU kernels with `@gpu`: SPIR-V or PTX, shared types, no heap, no I/O, no recursion. | v0.1 |
| R-L3-4 | Cluster stages with `@stage`. Node failures are typed errors. | v0.1 |

## Compliance, security, verification, tests

| ID | Requirement | Source |
|---|---|---|
| R-CMP-1 | Every rule has `"off"`, `"warn"`, or `"error"`. | v0.1 |
| R-CMP-2 | Gates: lines, complexity, nesting, mutation, format. | v0.1 |
| R-CMP-3 | An escape-hatch budget. Every hatch has a reason. | v0.1 |
| R-SEC-1 | Taint tracking per sink. Validation does not remove taint. | v0.1, v0.2 |
| R-SEC-2 | Secret scans and weak-crypto bans. | v0.1 |
| R-VER-1 | `prove` blocks lower to SMT and return counterexamples. | v0.1 |
| R-VER-2 | The core language rules are formally proven. | Chat |
| R-TST-1 | `test` blocks run on the real runtime. | v0.1, v0.2 |
| R-TST-2 | Fuzzing and property tests from types. | v0.1 |
| R-TST-3 | Unit, integration, and end-to-end tests, in separate test files. | Chat |
| R-TST-4 | Coverage of the code under test. | Chat |
| R-TST-5 | Mutation tests that show whether the tests can catch bugs. | Chat |
| R-TST-6 | Docs come from passing tests: text, recipe, and real output, in an ordered tree. | Chat |
| R-TST-9 | The VM and the tools pass the same kinds of gates that PRPL code must pass. | Chat |
| R-TST-10 | Table tests like `it.each`, and factories for test data, in the language. | Chat |
| R-TST-11 | Snapshot tests in the language. | Chat |
| R-TST-12 | Integration and end-to-end tests written in PRPL, with tiers. | Chat |
| R-TST-13 | Mutation tests can skip a place, but only with a reason. | Chat |
| R-CHK-1 | A static type checker finds type errors before anything runs, in code that never runs too. | Chat |
| R-SET-1 | The program's settings in `cluster.toml` are read and checked. | v0.2, Chat |
| R-MEM-13 | A loop that keeps replacing a value gives a warning. A ring queue of fixed size keeps such memory flat. | Chat |
| R-MEM-11 | Zero-storage mode: memory never goes to disk. Running out gives a typed MemoryError that code must handle, at a memory boundary. | Chat |
| R-DST-1 | The scheduler setting: `work_stealing` or `pinned`, with a number of cores. | v0.2 |
| R-OBS-2 | Telemetry: off by default, to a file, or streamed without blocking. | Chat |
| R-MEM-12 | A memory budget, reported by the profiler. Compaction pauses are still backlog. | Chat |

## Tools

| ID | Requirement | Source |
|---|---|---|
| R-TOOL-1 | One binary `prpl`. | v0.1 |
| R-TOOL-2 | `prpl ast` prints the typed AST with complexity, mutation, allocation, and taint data. | v0.1 |
| R-TOOL-3 | `prpl check --json` and `prpl fix` with patches. | v0.2 |
| R-TOOL-4 | `prpl fmt --check`, `prpl test`, `prpl prove`, `prpl sec`, `prpl build --profile`. | v0.1 |
| R-TOOL-5 | `llms.txt` under 4,000 tokens. | v0.2 |
| R-TOOL-6 | A working VM so people can see the language run. | Chat |
| R-TOOL-7 | Tree shaking: the build leaves out code that nothing reaches. | Chat |

## Backlog requirements

These came up after the proof of concept. Each one maps to an item in `BACKLOG.md`. They have no spec rules yet. The traceability report lists them apart, so they do not count as covered.

| ID | Requirement | Source |
|---|---|---|
| R-DST-2 | Paused tasks move between nodes. A task is a closed value: state ID, region, and hashes of frozen parent data. | v0.2 |
| R-DST-3 | The VM simulates several nodes, the transport, slow links, lost nodes, and split networks. | Chat |
| R-MEM-9 | Slab slots have states EMPTY, LIVE, PINNED, and SPILLED, with a 7-bit owner hash in a control byte array. | v0.2 |
| R-MEM-10 | Cold memory spills to disk under pressure, in least-recently-used order, and comes back when touched. | v0.2, Chat |
| R-BLD-1 | Native builds for x86-64, ARM64, and RISC-V 64 on Linux, macOS, and Windows, from one machine. | v0.1, Chat |
| R-BLD-2 | A WebAssembly build for WASI and for browsers. | Chat |
| R-BLD-3 | An embedded profile: no operating system, fixed memory, no spill, no threads. | Chat |
| R-BLD-4 | A rootless container build, and a binary that enforces its own capabilities like a sandbox. | Chat |
| R-BLD-5 | SIMD: array math, pipelines, and pure `cap` loops over arrays use vector instructions. | v0.2, Chat |
| R-BLD-6 | Optimizations: inlining, escape analysis, bounds checks removed by proved facts, and pipeline fusion. | v0.1, Chat |
| R-BLD-7 | A JIT and a REPL. Hot code moves from the interpreter to compiled code. | v0.2, Chat |
| R-BLD-8 | Builds are reproducible. The same source and lock file give the same bytes. | Chat |
| R-OBS-1 | OpenTelemetry is built into the compiler: a span and metrics for each pass. | Chat |
| R-OBS-3 | Users can define their own spans, metrics, and exporters with a decorator. | Chat |
| R-OBS-4 | Profiles of the AST, the optimizer, and the binary, with flame graphs and coverage. | v0.1, Chat |
| R-TST-7 | Compute probes: tests can assert the number of steps, allocations, or bytes that code uses. | Chat |
| R-TST-8 | Fuzz tests from types with `prpl test --fuzz`. | v0.1 |
| R-TOOL-8 | A language server with diagnostics, hover, go to definition, rename, format, and fixes. | Chat |
| R-TOOL-9 | Syntax highlighting: a TextMate grammar and a tree-sitter grammar. | Chat |
| R-TOOL-10 | Man pages and `prpl help`, generated from the end-to-end doc tests. | Chat |
| R-TOOL-11 | Formats for language models: `llms.txt`, `kb.json`, the GBNF grammar, and `prpl sig` package signatures. | v0.2, Chat |
| R-TOOL-12 | A WebAssembly playground with an editor, the books, and the reference. | Chat |
| R-TOOL-13 | Python interop, and Parquet and Arrow schemas. | v0.2 |
