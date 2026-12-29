# `std/sort`

Parallel radix sort, stable/unstable sorts, `argsort`, `nth` selection, and `topk`.

## When to use

Use `std/sort` for high-throughput native sorting and `O(n)` order statistics.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `radix` | `sort.radix(...)` | Standard `std/sort` member `radix`. |
| `radix_parallel` | `sort.radix_parallel(...)` | Standard `std/sort` member `radix_parallel`. |
| `unstable` | `sort.unstable(...)` | Standard `std/sort` member `unstable`. |
| `stable` | `sort.stable(...)` | Standard `std/sort` member `stable`. |
| `argsort` | `sort.argsort(...)` | Standard `std/sort` member `argsort`. |
| `nth` | `sort.nth(...)` | Standard `std/sort` member `nth`. |
| `topk` | `sort.topk(...)` | Standard `std/sort` member `topk`. |
| `is_sorted` | `sort.is_sorted(...)` | Standard `std/sort` member `is_sorted`. |

## Errors, faults, and complexity

- **Errors and faults:** Out-of-bounds `nth` indices return `ValidationError` or fault `F002`.
- **Complexity:** Radix sort and `nth`/`topk` run in `O(n)`. Stable sort runs in `O(n log n)`.

## Runnable example

```prpl
use `std/sort`
let raw = [40, 10, 30, 20]
let s = sort.radix_parallel(raw)
let top2 = sort.topk(raw, 2)
assert(sort.is_sorted(s) && top2 == [40, 30], `sorts ascending and selects top-2`)
print(s, top2)
```

Back to [Standard Library Index](index.md).
