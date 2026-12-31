# PRPL Static Semantics and Memory Model

This page defines the static type system, memory model, error rules, and compliance levels in PRPL.

## Static Typing and Refinements

PRPL is statically typed with local type inference.
Bindings use `let` for immutable values and `let mut` for mutable values.
Changing an immutable binding fails compilation with `E003`.

1. Whole numbers (`int`) never mix implicitly with floating-point numbers (`float`).
2. Integer division uses `div(a, b)`, while `/` always returns `float` (`E009`).
3. Checked arithmetic traps signed overflow with runtime fault `F002`.
4. Physical units (`10<m>`, `2<s>`, `5<m/s>`) check dimensional compatibility at compile time (`E012`).
5. Refined types (`int(0, 100)`, `text(1, 64)`, `check(x => ...)`) verify bounds on construction and `as` casts.
6. Unions, intersections, records, and `enum` variants narrow via `if x is Variant(v)` (`E008`).

## Explicit Error Handling

PRPL has no unchecked exceptions.
Fallible functions return `T or E`.
Callers must handle errors explicitly with `or` or `is` (`E006`).
Using `or` to mask a typed error with a bare default emits warning `W001`.

## Ownership and Zero-GC Arena Memory Model

PRPL executes without a tracing garbage collector.
Every value belongs to a lexical scope or an explicit bounded region.

| Engine | Allocation Strategy | Reclamation | Primary Target |
| :--- | :--- | :--- | :--- |
| `tree` | Scoped hierarchical arena blocks | O(1) bulk rewind at scope exit | General native and server workloads |
| `slab` | Fixed-size static slab allocator | Deterministic slot reuse | Embedded MCUs and real-time budgets |

1. Wrap bounded allocations in `mem.limit(14<MB>) { ... } or fallback` to cap peak memory.
2. Values returned out of a scope promote cleanly into the parent arena mark.
3. `Ring<T>` (`std/queue`) provides fixed-capacity FIFO buffers with O(1) overwrite semantics.
4. `Board<T>` (`std/board`) provides snapshot-isolated MVCC state sharing without data races.
5. Running out of memory outside every `mem.limit` boundary traps cleanly with `F008`.

## Bounded Concurrency

PRPL provides structured concurrency through `for item in items cap N { ... }`.
A `cap` loop cannot mutate outer bindings (`E004`).
When the compiler cannot prove parallel safety, it runs in order and emits `W005`.
Async I/O runs without function color annotations on the native reactor.

## Language Compliance Levels (1, 2, and 3)

PRPL organizes language strictness into three progressive compliance levels set in `pkg.toml` or `--level N`.

| Level | Target Use Case | Enforced Rules |
| :--- | :--- | :--- |
| Level 1 | Scripts and prototypes | Core static types, explicit `or`, checked math, canonical syntax. |
| Level 2 | Production packages | Level 1 plus explicit `[capabilities]`, taint checks (`E016`), secret scan (`E035`), weak crypto bans (`E036`), and test tiers (`E043`). |
| Level 3 | Safety-critical and verified systems | Level 2 plus Z3 `prove` checks, mutation gates (`E041`, `E044`), zero-storage `mem.limit` (`E046`), GPU purity (`E022`), and strict taint (`E050`). |

Using a feature above the active package level fails compilation with `E030`.
Exceeding quality limits or escape-hatch budgets fails compilation with `E017` or `E019`.
