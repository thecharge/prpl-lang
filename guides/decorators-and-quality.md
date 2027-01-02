# Decorators, Code Quality, Spell Check & Profiling

Which check reports a long function, and which one reports a spelling mistake?
Set a line limit in `pkg.toml` for the first check. Use the [spelling example](package-spelling.md) for the second.

```mermaid
flowchart LR
  Long["Function over the line limit"] --> Check["prpl check"]
  Check --> Quality["E017"]
  Typo["Misspelled word in a comment"] --> Spell["prpl spell"]
  Spell --> Warning["W010"]
```

## Built-In & Custom `@decorator` Sandbox

Decorators transform functions and tests at compile time inside a capability-free sandbox.

| Decorator | Category | Purpose |
| :--- | :--- | :--- |
| `` @get(`/p`) ``, `` @post(`/p`) ``, `` @put(`/p`) ``, `` @patch(`/p`) ``, `` @delete(`/p`) `` | HTTP | Register a typed HTTP route handler |
| `` @sse(`/p`) ``, `` @stream(`/p`) `` | HTTP | Register a Server-Sent Events or chunked stream route |
| `` @group(`/prefix`) `` | HTTP | Apply a common path prefix to grouped routes |
| `@middleware` | HTTP | Run auth, RBAC, or logging before route handlers |
| `@validate(Schema)` | HTTP | Validate JSON request bodies and return HTTP 400 on error |
| `` @span(`name`) `` | Observability | Emit an OpenTelemetry span with duration and peak RSS |
| `` @stage(`name`) `` | Distributed | Mark a remote RPC boundary (`--serve-stage`) |
| `@checkpoint` | Distributed | Persist atomic SHA-256 stage checkpoints to disk |
| `@idempotent`, `@retry(N)` | Resilience | Retry fallible calls up to `N` attempts on failure |
| `@isolate` | Safety | Isolate fault recovery around a fallible call |
| `@gpu` | Hardware | Compile pure numeric kernel to SPIR-V, PTX, and WGSL |
| `@unit`, `@integration`, `@e2e` | Testing | Assign a test block to a test tier |
| `` @allow_mutation(`reason`) `` | Audit | Document intentional local mutation in strict packages |

### Complete Runnable Decorator Example

```prpl
use `std/http`

type CreateOrder = { item: text(1, 64), qty: int(1, 1000) }

@span(`orders.create`)
@validate(CreateOrder)
@post(`/orders`)
fn create_order(req: record): record {
    return http.json(201, { item: req.body.item, qty: req.body.qty })
}
```

A custom `@decorator` function named `retry` takes precedence over the built-in retry policy.
Remove that declaration to use the built-in policy. Pair `@retry(N)` with `@idempotent`.

The checker follows calls between named functions when validating `@pure`.
A helper calling `print` makes its callers impure.
`@pure` functions run no I/O, mutate no globals, and allow CSE and loop hoisting.
`@hot` marks performance-critical functions for `.text.hot` placement and keeps them inlined in `entry.c`.
`@cold` moves rare error or fallback paths into `.text.cold` to preserve instruction-cache locality.
Exported functions receive the same marker checks as private functions.
Use `@verify(post)` or `@verify(pre, post)`. An empty contract fails checking.
Run `prpl prove` separately to check the contract.

Custom `@decorator` functions follow strict security rules.

- Custom decorators cannot run file, network, or shell I/O (`E015`).
- Custom decorators cannot mutate global state (`E018`).
- Custom decorators cannot bypass security, memory, or taint invariants (`E019`).
- See runnable examples in `examples/22_pattern_factory.prpl` through `examples/26_pattern_decorator.prpl`.

## Code Quality Standards (`[compliance]`)

Enforce clean, reviewable code without external linters or CI scripts.

```toml
[compliance]
max_file_lines = 400
max_fn_lines = 50
max_params = 7
max_nesting = 4
max_complexity = 10
format = "error"
```

Violations report clear `E017` diagnostics in `prpl check`, `prpl build`, and the LSP.

## Built-In Offline Spell Checker (`prpl spell`)

Check identifiers, comments, documentation comments, and Markdown offline.
See [package spelling](package-spelling.md) for dictionary examples.

```bash
prpl spell --check .
prpl spell --fix src/main.prpl
prpl spell --json --dict custom.txt --exclude vendor/ .
```

Configure custom word lists and exclusions in `pkg.toml`.

```toml
[spell]
enabled = true
dictionary_file = "words.txt"
extra_words = ["prpl", "musl", "ripgrep", "wasm", "seccomp"]
ignore = ["todo", "ndjson"]
exclude_paths = ["third_party/**", "generated/**"]
```

Use `// prpl-spell:ignore word` to accept that word in this file.
The editor underlines spelling warnings and offers corrections.

[Check a package dictionary and fix a typo](package-spelling.md).

## Native & VM Profiling (`prpl profile`)

Measure real wall time, OS peak RSS, and per-function allocations without external profilers.

```bash
prpl profile examples/05_mem_limit.prpl
prpl profile --native --json examples/05_mem_limit.prpl
prpl profile --flamegraph out.folded examples/05_mem_limit.prpl
```
