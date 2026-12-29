# `std/set`

Immutable mathematical set with `add`, `remove`, `union`, `intersection`, and `difference`.

## When to use

Use `std/set` for deduplication and fast membership checks.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `new` | `set.new(): any[]` | Create an empty ordered set. |
| `from_list` | `set.from_list(xs: any[]): any[]` | Create an ordered deduplicated set preserving first-seen order. |
| `add` | `set.add(s: any[], item: any): any[]` | Return a set containing `item` without duplicates. |
| `remove` | `set.remove(s: any[], item: any): any[]` | Return a set with `item` removed. |
| `has` | `set.has(s: any[], item: any): bool` | Return `true` when `item` is present in `s`. |
| `len` | `set.len(s: any[]): int` | Return the number of unique items in `s`. |
| `union` | `set.union(a: any[], b: any[]): any[]` | Return the ordered union of `a` and `b`. |
| `intersection` | `set.intersection(a: any[], b: any[]): any[]` | Return items present in both `a` and `b`. |
| `difference` | `set.difference(a: any[], b: any[]): any[]` | Return items present in `a` and not in `b`. |

## Errors, faults, and complexity

- **Errors and faults:** Never fails on hashable values.
- **Complexity:** Insert and lookup run in `O(1)` average time. Set algebra runs in `O(n + m)`.

## Runnable example

```prpl
use `std/set`
let a = set.from_list([1, 2, 3])
let b = set.from_list([2, 3, 4])
let common = set.intersection(a, b)
assert(set.len(common) == 2 && set.has(common, 2), `intersection keeps shared items`)
print(set.len(common))
```

Back to [Standard Library Index](index.md).
