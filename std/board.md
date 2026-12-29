# `std/board`

Snapshot-isolated MVCC key-value board for safe concurrent state sharing.

## When to use

Use `std/board` for shared counters, caches, and concurrent worker state.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `open` | `board.open(options?: text \| { storage: text }): Board<T>` | Open a board. Choose exclusive for dense rows, cow for shared values, or dedup for repeated text. |
| `get` | `board.get(b: Board<T>, key: text): T?` | Read a key from the board, returning null if absent. |
| `put` | `board.put(mut b: Board<T>, key: text, val: T): void` | Write a key-value entry into the board. |
| `get_or_make` | `board.get_or_make(mut b: Board<T>, key: text, make: fn(): T): T` | Single-flight read or compute-and-store for a key. |
| `delete` | `board.delete(mut b: Board<T>, key: text): bool` | Delete a key from the board. |
| `keys` | `board.keys(b: Board<T>): text[]` | Return all keys currently in the board. |
| `len` | `board.len(b: Board<T>): int` | Return the number of entries in the board. |
| `Board` | `board.Board(...)` | Standard `std/board` member `Board`. |

## Errors, faults, and complexity

- **Errors and faults:** Missing keys return `null`. Handle them with `or`.
- **Complexity:** Reads and writes run in `O(1)` average time.

## Runnable example

```prpl
use `std/board`
let b: Board<int> = board.open()
board.put(b, `hits`, 42)
let hits = board.get(b, `hits`) or 0
assert(hits == 42 && board.len(b) == 1, `board stores and reads key`)
print(hits)
```

Back to [Standard Library Index](index.md).
