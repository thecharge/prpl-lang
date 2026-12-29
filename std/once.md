# `std/once`

Write-once initialization cells (`new`, `set`, `get`, `get_or`) for lazy singletons.

## When to use

Use `std/once` to initialize a shared value exactly once.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `new` | `once.new(): record` | Create an uninitialized single-assignment cell. |
| `is_set` | `once.is_set(cell: record): bool` | Return `true` when `cell` has been initialized. |
| `set` | `once.set(cell: record, val: any): record` | Initialize `cell` with `val` if unset; subsequent calls keep the first value. |
| `get` | `once.get(cell: record): any?` | Return the initialized value, or `null` if unset. |
| `get_or` | `once.get_or(cell: record, fallback: any): any` | Return the initialized value, or `fallback` if unset. |

## Errors, faults, and complexity

- **Errors and faults:** Reading an unset cell returns `null`. Use `once.get_or` for a default.
- **Complexity:** All cell operations run in `O(1)` time.

## Runnable example

```prpl
use `std/once`
let cell = once.set(once.new(), 99)
assert(once.is_set(cell) && once.get_or(cell, 0) == 99, `once cell stores initial value`)
print(once.get_or(cell, 0))
```

Back to [Standard Library Index](index.md).
