# Chapter 7: Zero-GC Memory Backends, `mem.limit`, `Ring`, and `Board`
PRPL uses zero garbage collection.
Scoped arenas free every allocation in O(1) time when a block exits.
`mem.limit(14<MB>)` caps all allocations inside the block.

## Swappable Memory Backends (`pkg.toml`)
Choose a backend in `[memory]` without changing PRPL code.

| Backend | Best For | Limits & Spill |
| :--- | :--- | :--- |
| `tree` | Request-scoped APIs and pipelines | 64 KiB arena pages; O(1) bulk reset; optional disk spill |
| `slab` | Long-lived services with mixed object sizes | Segregated size classes with CLOCK eviction |
| `fixed_slab` | Bare-metal embedded MCUs (`no_std`) | Static pre-allocated buffer; zero OS heap |
| `heap` | FFI interop and standard allocator parity | Direct OS allocator under `mem.limit` accounting |

<!-- ANIM:memory-backends -->

## Step-by-Step: Bound Memory, Ring, and Board
1. Wrap work in `mem.limit(14<MB>) { ... } or exit ...`.
2. Use `Ring<T>` (`queue.ring(N)`) for fixed sliding windows.
3. Use `Board<T>` (`board.open()`) for lock-free MVCC state across workers.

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
