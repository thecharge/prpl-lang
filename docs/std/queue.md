# `std/queue`

Fixed-capacity `Ring<T>` circular buffer that overwrites the oldest item when full.

## When to use

Use `std/queue` for sliding telemetry windows and bounded event logs.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `ring` | `queue.ring(cap: int): Ring<T>` | Create a fixed-capacity flat-memory circular buffer. |
| `push` | `queue.push(mut r: Ring<T>, val: T): void` | Push an item onto the ring buffer (overwrites oldest when full). |
| `pop` | `queue.pop(mut r: Ring<T>): T?` | Pop the oldest item from the ring buffer, or null if empty. |
| `items` | `queue.items(r: Ring<T>): T[]` | Snapshot all ring items in FIFO order. |
| `len` | `queue.len(r: Ring<T>): int` | Number of items currently stored in the ring. |
| `Ring` | `queue.Ring(...)` | Standard `std/queue` member `Ring`. |

## Errors, faults, and complexity

- **Errors and faults:** Popping an empty ring returns `null`. Handle with `or`.
- **Complexity:** Push and pop run in `O(1)` time with zero dynamic growth.

## Runnable example

```prpl
use `std/queue`
let mut r: Ring<int> = queue.ring(2)
queue.push(r, 10)
queue.push(r, 20)
queue.push(r, 30)
assert(queue.items(r) == [20, 30] && queue.len(r) == 2, `ring evicts oldest item`)
print(queue.items(r))
```

Back to [Standard Library Index](index.md).
