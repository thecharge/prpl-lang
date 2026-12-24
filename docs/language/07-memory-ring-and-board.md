# Chapter 7: Zero-GC Memory Backends, `mem.limit`, `Ring`, and `Board`
Keep three recent readings and a separate counter. Which values survive the fourth write?
A ring has a fixed number of positions. A board associates a value with a name.

## Follow the writes
1. Add the integers from one through ten. The sum is 55.
2. Push 10, 20 and 30 into the ring. All three positions are full.
3. Push 40. It replaces 10. Reading from oldest to newest now gives 20, 30 and 40.
4. Store 7 under `hits` on the board. The ring still contains the same three readings.

## Limit the calculation
`mem.limit` sets a budget for managed storage inside the block. The example uses 14 MB.
The fallback ends the program if the calculation exceeds that budget.
The ring and board are created after the block. They have separate lifetimes.

[Compare four storage engines](../guides/memory-and-cluster.md#replay) with two ring sizes.
Follow the copy of the first reading on the board after it leaves the ring.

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
