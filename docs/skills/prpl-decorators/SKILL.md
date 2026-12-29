---
name: prpl-decorators
description: Complete catalog of all PRPL built-in decorators, level rules, sandbox constraints, and escape hatches.
---

# PRPL Built-In Decorators

Decorators apply above declarations (`@name` or `@name(args)`). Custom `@decorator` functions run in a pure, mutation-free sandbox.

## Complete Compiler Catalog

- **Testing**: `@unit`, `@integration`, `@e2e`, `@property`, `@mutate_skip(\`reason\`)`.
- **HTTP routing**: `@get`, `@post`, `@put`, `@patch`, `@delete`, `@sse`, `@stream`, `@group`, `@middleware`, `@validate`, `@route`.
- **Distributed & GPU**: `@stage(\`name\`)`, `@checkpoint`, `@gpu` (Level 3).
- **Observability & resilience**: `@span(\`name\`)`, `@trace`, `@idempotent`, `@retry(N)`, `@isolate`.
- **Compiler & layout**: `@pure`, `@const_eval`, `@hot`, `@cold`, `@verify(pre, post)`, `@pack`, `@align(N)`, `@pin`, `@decorator`.
- **Audited escape hatches**: `@allow_mutation(\`reason\`)`, `@allow_unsafe(\`reason\`)`, `@ignore_metric(\`reason\`)` (need explicit justification).

```prpl
@pure
@hot
fn double_safe(x: int): int {
    return x * 2
}

@idempotent
@retry(2)
fn fetch_code(n: int): int {
    return n + 1
}

assert(double_safe(21) == 42, `pure hot fn`)
assert(fetch_code(199) == 200, `idempotent retry`)
```
