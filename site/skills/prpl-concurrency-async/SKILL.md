---
name: prpl-concurrency-async
description: Use bounded for ... cap N concurrency, W005 safety rules, Board<T>, Ring<T>, and zero-color async I/O.
---

# PRPL Bounded Concurrency and Zero-Color Async

PRPL provides structured concurrency without `async`/`await` coloring.
Native builds schedule sockets and timers on an M:N `io_uring` / `epoll` / `kqueue` reactor with admission control and timeouts.

## Concurrency Primitives

- **Bounded fan-out (`for ... cap N`)**: runs up to `N` workers and yields results in deterministic input order (`cap auto` sizes to cores).
- **Parallel safety (`W005`)**: if a `cap` body mutates shared outer state, the compiler fails closed to ordered execution with `W005`.
- **State sharing**: use `Board<T>` (`std/board`) for MVCC snapshots and `Ring<T>` (`std/queue`) for fixed-memory channels.
- **Zero-color async I/O**: `http.serve(addr, handler, max_req, opts)` handles concurrent connections cooperatively.

```prpl
use `std/board`
use `std/queue`

fn square(x: int): int {
    return x * x
}

let squares = for n in 1..=6 cap 4 {
    yield square(n)
}
assert(squares == [1, 4, 9, 16, 25, 36], `deterministic cap order`)

let mut b: Board<int> = board.open()
board.put(b, `done`, squares.len)
assert((board.get(b, `done`) or 0) == 6, `mvcc board`)

let mut r: Ring<int> = queue.ring(2)
queue.push(r, 10)
queue.push(r, 20)
queue.push(r, 30)
assert(queue.items(r) == [20, 30], `bounded ring`)
```
