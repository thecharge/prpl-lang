# Chapter 7: Zero-GC Memory, `mem.limit`, `Ring`, and `Board`
PRPL allocates values inside scoped regions and frees each region in O(1) time on exit.
Use `mem.limit(14<MB>) { ... }` with PRPL unit literals to enforce an exact memory ceiling.
Fixed-capacity `Ring` buffers and MVCC `Board` stores share data safely without a garbage collector.

```mermaid
stateDiagram-v2
    [*] --> ScopeEnter: Enter block or mem.limit(14<MB>)
    ScopeEnter --> Allocate: Bump-allocate in 64 KiB page
    Allocate --> Adopt: Return or yield promotes result
    Allocate --> ScopeExit: Normal exit, error, or defer unwind
    Adopt --> ScopeExit
    ScopeExit --> [*]: O(1) page reset
```

```prpl
use "std/mem"

use "std/queue"

use "std/board"

test "Bounded Memory, Ring Buffer, and MVCC Board" {
    let bounded = mem.limit(14<MB>) {
        let mut total = 0
        for i in 1..=10 {
            total += i
        }
        return total
    } or exit "memory budget exceeded"

    let mut r: Ring<int> = queue.ring(3)
    queue.push(r, 10)
    queue.push(r, 20)
    queue.push(r, 30)
    queue.push(r, 40)
    let items = queue.items(r)

    let mut b: Board<int> = board.open()
    board.put(b, "hits", 7)
    let hits = board.get(b, "hits") or 0

    assert(bounded == 55 && items == [20, 30, 40] && hits == 7, "mem.limit, Ring, and Board")
    print("bounded={bounded} ring={items} board={hits}")
}
```

Output:

```text
bounded=55 ring=[20, 30, 40] board=7
```

Verified test: `Bounded Memory, Ring Buffer, and MVCC Board` (`209649f665d4`).
