# Decorators, Code Quality, Spell Check & Profiling

PRPL embeds decorators, architectural quality gates, spell checking, and native profiling directly into the toolchain.

```mermaid
flowchart LR
  Code["Source File"] --> Expand["@decorator Sandbox"]
  Expand --> Quality["[compliance] Gate (E017)"]
  Code --> Spell["prpl spell + LSP W010"]
  Quality --> Build["Compile & prpl profile"]
```

## Built-In & Custom `@decorator` Sandbox

Decorators transform functions at compile time inside a capability-free sandbox.

| Decorator | Purpose |
| --- | --- |
| `@span("name")` | Emits an OpenTelemetry span with duration and peak RSS |
| `@stage("name")` | Marks a distributed RPC boundary (`--serve-stage`) |
| `@checkpoint` | Persists atomic stage checkpoints to disk |
| `@retry(N)` | Retries fallible calls up to `N` times |
| `@gpu` | Compiles the kernel to SPIR-V, PTX, and WGSL |
| `@allow_mutation("reason")` | Audits explicit local mutation in Level 2/3 code |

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

Check identifiers, comments, doc comments, and string literals offline with zero external services.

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

Suppress a single line inline with `// prpl-spell:ignore`. The LSP surfaces typos live as `W010` quick-fixes.

## Native & VM Profiling (`prpl profile`)

Measure real wall time, OS peak RSS, and per-function allocations without external profilers.

```bash
prpl profile examples/05_mem_limit.prpl
prpl profile --native --json examples/05_mem_limit.prpl
prpl profile --flamegraph out.folded examples/05_mem_limit.prpl
```
