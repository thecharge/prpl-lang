# Chapter 7: Zero-GC Memory Backends, `mem.limit`, `Ring`, and `Board`
PRPL runs without a tracing garbage collector.
It pairs deterministic tree or slab arenas with fixed-capacity `Ring<T>` and MVCC `Board<T>`.
> **Why PRPL does this:** Scoped arenas and fixed-capacity rings guarantee bounded latency with zero stop-the-world GC pauses.
## Follow the Telemetry Ring and Metrics Board
1. Wrap batch aggregation inside `mem.limit(14<MB>)` to enforce a hard memory ceiling.
2. Inspect live memory usage with `mem.used()` and `mem.peak()`.
3. Push four latency readings into a 3-slot `Ring<int>`. The oldest reading drops automatically.
4. Publish summary counters to a snapshot-isolated `Board<int>`.
## Common Errors
Exceeding `mem.limit(...)` returns `MemoryError`. Always handle it with `or`.
[Compare four storage engines](../guides/memory-and-cluster.md#replay) or [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvcXVldWVgCmxldCBtdXQgcjogUmluZzxpbnQ-ID0gcXVldWUucmluZygzKQpmb3IgdiBpbiBbMTAsIDIwLCAzMCwgNDAsIDUwXSB7IHF1ZXVlLnB1c2gociwgdikgfQphc3NlcnQocXVldWUuaXRlbXMocikgPT0gWzMwLCA0MCwgNTBdKQpwcmludChxdWV1ZS5pdGVtcyhyKSkK&level=2).
## Exercise
Push `50` into the 3-slot ring and assert that `queue.items(r)` equals `[30, 40, 50]`.
<details><summary>Show solution</summary> `queue.push(latencies, 50); assert(queue.items(latencies) == [30, 40, 50])`</details>

```prpl
use `std/mem`

use `std/queue`

use `std/board`

use `std/board` as counters

test `Bounded Memory, Ring Buffer, and MVCC Board` {
    let bounded = mem.limit(14<MB>) {
        let mut total = 0
        for i in 1..=10 { total += i }
        return total
    } or exit `memory budget exceeded`
    let mut latencies: Ring<int> = queue.ring(3)
    queue.push(latencies, 10)
    queue.push(latencies, 20)
    queue.push(latencies, 30)
    queue.push(latencies, 40)
    let recent = queue.items(latencies)
    let mut metrics: Board<int> = board.open()
    board.put(metrics, `requests`, 7)
    board.put(metrics, `p99_ms`, recent[-1])
    let requests = board.get(metrics, `requests`) or 0
    let p99 = board.get(metrics, `p99_ms`) or 0
    let used_bytes = mem.used()
    let peak_bytes = mem.peak()
    assert(bounded == 55 && recent == [20, 30, 40], `mem.limit and ring eviction`)
    assert(requests == 7 && p99 == 40, `board publishes telemetry counters`)
    assert(used_bytes >= 0 && peak_bytes >= used_bytes, `memory counters stay monotonic`)
    print(`bounded={bounded} ring={recent} requests={requests} p99={p99}`)
}
```

Output:

```text
bounded=55 ring=[20, 30, 40] requests=7 p99=40
```

Verified test: `Bounded Memory, Ring Buffer, and MVCC Board` (`b99f59aaeecd`).
