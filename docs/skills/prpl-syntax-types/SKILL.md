---
name: prpl-syntax-types
description: PRPL core syntax, refined types, enum matching, record spread, or error recovery, mem.limit, and comprehensions.
---

# PRPL Core Syntax and Types

Inspect `pkg.toml` first (`level = 2` enables `std/mem` and `yield`).
Use backticks for text (`E001` rejects quotes), `let`/`let mut`, and `div(a, b)` for integer division.

## Core Type and Control Idioms

- **Refined / constrained types (`where`-style predicates)**: `int(1, 65535)`, `text(2, 32)`, or `int check(n => n % 2 == 0, \`even\`)`.
- **Tagged unions (`enum` + `match` via `if ... is`)**: narrow variants exhaustively with `if res is Lookup.Ok(v)`.
- **Record spread (`...`)**: extend records cleanly without mutation using `{ ...base, role: \`admin\` }`.
- **Error recovery (`or`)**: propagate with `or return` or supply a fallback with `or default`.
- **Bounded memory & comprehensions**: guard work with `mem.limit(14<MB>) { ... } or fallback` and build lists with `for x in xs { yield ... }`.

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
}
let evens = mem.limit(14<MB>) {
    let n: Even = 4
    return for i in 1..=n {
        yield i * 2
    }
} or []
assert(evens == [2, 4, 6, 8], `mem.limit comprehension`)
```
