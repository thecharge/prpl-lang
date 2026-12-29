# `std/search`

Binary, lower/upper bound, interpolation, Eytzinger, and B-tree cache-friendly search.

## When to use

Use `std/search` for low-latency lookups over sorted numeric arrays.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `binary` | `search.binary(...)` | Standard `std/search` member `binary`. |
| `lower_bound` | `search.lower_bound(...)` | Standard `std/search` member `lower_bound`. |
| `upper_bound` | `search.upper_bound(...)` | Standard `std/search` member `upper_bound`. |
| `interp` | `search.interp(...)` | Standard `std/search` member `interp`. |
| `eytzinger_build` | `search.eytzinger_build(...)` | Standard `std/search` member `eytzinger_build`. |
| `eytzinger` | `search.eytzinger(...)` | Standard `std/search` member `eytzinger`. |
| `btree_build` | `search.btree_build(...)` | Standard `std/search` member `btree_build`. |
| `btree` | `search.btree(...)` | Standard `std/search` member `btree`. |

## Errors, faults, and complexity

- **Errors and faults:** Returns `-1` when a target key is not present.
- **Complexity:** Binary and Eytzinger search run in `O(log n)`. Build runs in `O(n)`.

## Runnable example

```prpl
use `std/search`
let xs = [10, 20, 30, 40, 50]
let idx = search.binary(xs, 30)
let eyt = search.eytzinger_build(xs)
let pos = search.eytzinger(eyt, 30)
assert(idx == 2 && pos > 0 && eyt[pos] == 30, `binary and Eytzinger find 30`)
print(idx, pos)
```

Back to [Standard Library Index](index.md).
