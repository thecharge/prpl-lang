---
name: prpl-syntax-types
description: PRPL core syntax, refined types, enum matching, record spread, or error recovery, mem.limit, and comprehensions.
---

# PRPL Core Syntax and Types

Inspect `pkg.toml` first (`level = 2` enables `std/mem` and `yield`).
Use backticks for text (`E001` rejects quotes), `let`/`let mut`, and `div(a, b)` for integer division.

## Core Type and Control Idioms

- **Refined (`where`-style) types**: `int(1, 65535)`, `text(2, 32)`, `int check(n => n % 2 == 0, \`even\`)`. Narrow `int` via `let port: Port = p as Port or return ...`.
- **Tagged unions (`enum` + `if ... is`)**: bind a variable name `v` in `if res is Lookup.Ok(v) { ... }` (never a literal inside `Variant(...)`).
- **Record spread (`...`)**: `{ ...base, role: \`admin\` }`.
- **Error recovery (`or`)**: `or return` or `or default`.
- **Bounded memory & comprehensions**: `mem.limit(14<MB>) { ... } or fallback` and `for x in xs { yield ... }`.

```prpl
use `std/mem`

type Port = int(1, 65535)
type Even = int check(n => n % 2 == 0, `must be even`)
type User = { name: text(1, 32), port: Port }

enum Lookup {
    Ok(User),
    Miss(text),
}

let base: User = { name: `ada`, port: 8080 }
let admin = { ...base, role: `admin` }
let res = Lookup.Ok(base)
if res is Lookup.Ok(u) {
    assert(u.port == 8080 && admin.role == `admin`, `spread and match`)
} else {
    assert(false, `expected Ok`)
}
let miss = Lookup.Miss(`not found`)
if miss is Lookup.Miss(msg) {
    assert(msg == `not found`, `miss variant binds variable msg`)
} else {
    assert(false, `expected Miss`)
}
let evens = mem.limit(14<MB>) {
    let n: Even = 4
    return for i in 1..=n {
        yield i * 2
    }
} or []
assert(evens == [2, 4, 6, 8], `mem.limit comprehension`)
```
