# PRPL v1.0 Syntax Reference

PRPL uses one clean syntax across all three progressive levels.
Every statement ends with a newline and never uses semicolons.

## Progressive Levels

| Level | Focus | Unlocked Features |
| :--- | :--- | :--- |
| Level 1 | Core scripting and apps | `let`, `fn`, `if`/`else`, `for`, `type`, `enum`, `is`, `or`, raw strings, slices, destructuring |
| Level 2 | Systems and concurrency | `cap`, `defer`, `yield`, `|>`, `mem.limit`, `Ring`, `Board`, physical units, `prove` |
| Level 3 | Distributed and hardware | `@stage`, `@checkpoint`, `@gpu`, `@pack`, `@align`, `@allow_unsafe`, `extern fn` |

## Bindings and Types

Use `let` for immutable bindings and `let mut` for mutable bindings.
PRPL has no `const` keyword because `let` is immutable by default.

```prpl
let count: int = 42
let mut total = 0
let ratio: float = 3.14
let active: bool = true
```

## Strings and Text

PRPL provides three distinct string literals with clear rules.

| Literal | Interpolation `{expr}` | Escapes `\` | Multiline |
| :--- | :--- | :--- | :--- |
| `"hello {name}"` | Yes | Yes | No |
| `"""..."""` | Yes | Yes | Yes |
| `` `raw\path\{x}` `` | No | No | Yes |

Backtick literals are always pure raw strings.
Every `text` value is natively iterable and streamable (`for ch in s`, `s.chars()`, `s.lines()`, `s.chunks(n)`).

## Unified Ranges and Slices

PRPL uses `..` for half-open ranges and `..=` for inclusive ranges everywhere.
The `...` operator is strictly for spread, rest patterns, and variadic parameters.

```prpl
for i in 0..4 {
    print(i)
}
for i in 1..=3 {
    print(i)
}
let xs = [10, 20, 30, 40, 50]
let a = xs[1..3]
let b = xs[1..=2]
let c = xs[-2..]
```

## Destructuring

Destructure records, renamed nested fields, and arrays with `_` wildcards and `...rest`.

```prpl
let obj = { user: { full_name: "Ada" }, items: [1, 2, 3, 4] }
let { user: { full_name: name }, items: [first, ...rest] } = obj
let [head, ...mid, last] = [10, 20, 30, 40]
```

## Schemas, Enums, and Errors

Define constrained record schemas with `type` and tagged variants with `enum`.
Validate external `Data` with `as` and handle failures explicitly with `or`.

```prpl
type User = {
    name: text(1, 80)
    age: int(0, 150)
    role: text = "member"
}

enum Status {
    Ok(int)
    Failed(text)
}
```

## Memory, Concurrency, Streams, and Proofs

- Bound memory with PRPL unit literals: `mem.limit(14<MB>) { ... } or exit "OOM"`.
- Run bounded parallel loops safely: `for item in items cap 4 { ... }`.
- Build lazy pull-based pipelines with `yield` generators and `|>`.
- Prove invariants statically across all 64-bit inputs with `prove "name" { ... }`.
- Emit OpenTelemetry spans with `@span("name")` and run with `prpl run --otel`.
