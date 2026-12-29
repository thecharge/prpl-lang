# `std/map`

Immutable key-value dictionary with pipe-friendly `set`, `get`, `remove`, and `merge`.

## When to use

Use `std/map` for dynamic lookup tables, headers, and permission maps.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `new` | `map.new(): record` | Create an empty ordered map. |
| `set` | `map.set(m: record, key: text, val: any): record` | Return a map with `key` mapped to `val`, preserving insertion order. |
| `get` | `map.get(m: record, key: text): any?` | Return the value stored at `key`, or `null` if absent. |
| `has` | `map.has(m: record, key: text): bool` | Return `true` when `key` exists in `m`. |
| `remove` | `map.remove(m: record, key: text): record` | Return a map with `key` removed. |
| `keys` | `map.keys(m: record): text[]` | Return all keys in insertion order. |
| `values` | `map.values(m: record): any[]` | Return all values in insertion order. |
| `len` | `map.len(m: record): int` | Return the number of entries in `m`. |
| `merge` | `map.merge(a: record, b: record): record` | Return a map combining `a` with entries from `b` overriding conflicts. |

## Errors, faults, and complexity

- **Errors and faults:** Missing keys return `null`. Recover with `or`.
- **Complexity:** Lookups and updates run in `O(1)` amortized or `O(log n)` time.

## Runnable example

```prpl
use `std/map`
let m = map.new() |> map.set(`a`, 1) |> map.set(`b`, 2)
let v = map.get(m, `a`) or 0
assert(v == 1 && map.len(m) == 2 && map.has(m, `b`), `map stores and retrieves keys`)
print(v, map.len(m))
```

Back to [Standard Library Index](index.md).
