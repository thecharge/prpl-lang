# `std/pool`

Bounded reusable object pool (`new`, `acquire`, `release`, `len`, `capacity`).

## When to use

Use `std/pool` to reuse fixed-capacity connections or scratch buffers.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `new` | `pool.new(capacity: int): record` | Create a bounded reusable object pool with maximum `capacity`. |
| `release` | `pool.release(p: record, item: any): record` | Return `item` to `p` when below capacity; drops excess safely. |
| `acquire` | `pool.acquire(p: record): record` | Pop an idle item from `p`, returning `{ hit, value, pool }`. |
| `len` | `pool.len(p: record): int` | Return the number of idle items currently stored in `p`. |
| `capacity` | `pool.capacity(p: record): int` | Return the maximum capacity configured for `p`. |

## Errors, faults, and complexity

- **Errors and faults:** Acquiring from an empty pool returns `null`. Handle with `or`.
- **Complexity:** Acquire and release run in `O(1)` time.

## Runnable example

```prpl
use `std/pool`
let p = pool.release(pool.new(2), `conn-1`)
let got = pool.acquire(p)
assert(got.hit && got.value == `conn-1` && pool.capacity(p) == 2, `pool recycles bounded items`)
print(got.value)
```

Back to [Standard Library Index](index.md).
