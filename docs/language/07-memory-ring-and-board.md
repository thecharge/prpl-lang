# Chapter 7: Memory Model, Arenas, `Ring`, and `Board`
PRPL has no garbage collector. Every scope allocates in a region and frees it in O(1) time on exit.
`mem.limit(14<MB>)` bounds **all** allocations inside the block: strings, lists, records, and buffers.

## Swappable Memory Backends (`pkg.toml`)
Configure the backend and spill policy in `pkg.toml` without changing your PRPL source code:

| Setting (`[memory]` in `pkg.toml`) | Options | Behavior |
| :--- | :--- | :--- |
| `backend` | `tree`, `slab`, `fixed_slab`, `heap` | Scoped 64 KiB arena tree, segregated slab, static embedded slab, or OS heap |
| `spill` | `disk`, `forbid` | Spill cold pages to temp disk when full, or trap `MemoryError` (`F005`) |

## Bounded Structures: `Ring` and `Board`
- **`Ring<T>`** (`queue.ring(N)`): A fixed-size circular buffer that overwrites the oldest entry when full.
- **`Board<T>`** (`board.open()`): A thread-safe MVCC key-value store for sharing state across workers.

See [Memory Engines & Cluster](../guides/memory-and-cluster.html) for full visual architecture diagrams and `pkg.toml` recipes.

```prpl
use `std/mem`

use `std/queue`

use `std/board`

test `Bounded Memory, Ring Buffer, and MVCC Board` {
    let bounded = mem.limit(14<MB>) {
        let mut total = 0
        for i in 1..=10 {
            total += i
        }
        return total
    } or exit `memory budget exceeded`

    let mut r: Ring<int> = queue.ring(3)
    queue.push(r, 10)
    queue.push(r, 20)
    queue.push(r, 30)
    queue.push(r, 40)
    let items = queue.items(r)

    let mut b: Board<int> = board.open()
    board.put(b, `hits`, 7)
    let hits = board.get(b, `hits`) or 0

    assert(bounded == 55 && items == [20, 30, 40] && hits == 7, `mem.limit, Ring, and Board`)
    print(`bounded={bounded} ring={items} board={hits}`)
}
```

Output:

```text
bounded=55 ring=[20, 30, 40] board=7
```

Verified test: `Bounded Memory, Ring Buffer, and MVCC Board` (`b6f3dd1443fa`).
