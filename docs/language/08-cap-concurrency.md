# Chapter 8: Run independent work with `cap`
Imagine calculating a square for every number in a list. Each calculation can start before its neighbor finishes.
`cap 2` lets two workers share the calculations. The output list keeps the original order.
> **Why PRPL does this:** Bounded `cap` loops deliver structured parallelism with deterministic output order and zero thread leaks.
The cap sets a maximum. A loop with shared effects can still run sequentially.
## Keep the results in order
1. Write a pure function for one work item.
2. Loop with `cap 2` and `yield` each result.
3. Check that output preserves exact input order.
## See which CPUs ran the workers
From the repository root on Linux, build the seven-square example.
The first setting limits the native pool to two workers. The second prints a startup trace on standard error.
```sh
prpl build --level 3 benchmarks/workers/squares.prpl -o ./squares
PRPL_THREADS=2 PRPL_TRACE_WORKERS=1 ./squares
```
The program prints `[1, 4, 9, 16, 25, 36, 49]`. Look for three kinds of trace lines.
| Line | How to read it |
| --- | --- |
| `workers cap=4 allowance=2 active=2 queue=shared` | The program asks for four workers. The limit allows two, including the caller. They use one queue. |
| `cpu id=1 socket=0 core=0 node=0 l3=0` | Logical CPU 1 belongs to processor package 0, core 0, memory node 0 and level-three cache 0. |
| `worker id=1 cpu=0` | Worker 1 started on logical CPU 0. Match the CPU number to its row to find the memory node. |
CPU numbers and worker order vary. Two logical CPUs with the same socket and core share a physical core.
A socket can contain several memory nodes. A value of `-1` means the operating system did not supply that information.
The operating system can move workers after startup. The trace cannot tell you where every later allocation lives.
Try `PRPL_THREADS=1` and compare the results. Only the caller runs the work.
With `cap auto`, the runtime uses the available CPU budget. Process affinity and CPU quotas can lower that budget.
## Work on other devices
Use `@stage` to name distributed stages and configure peers in `cluster.toml`.
Use `@gpu` for supported numeric kernels. Check the target guide before running on a device.
For microcontrollers, select an embedded profile and verify the pins against your board.
## Common Errors
Mutating an outer variable inside a `cap` loop triggers warning `W005`.
Yield each worker result instead and aggregate after the loop finishes.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=bGV0IGJhdGNoZXMgPSBbWzIwMF0sIFs1MDBdLCBbNDAwXSwgWzUwMCwgNTAyXV0KbGV0IHNjb3JlcyA9IGZvciBiIGluIGJhdGNoZXMgY2FwIDIgeyB5aWVsZCBiLmxlbiB9CmFzc2VydChzY29yZXMubGVuID09IDQpCnByaW50KHNjb3JlcykK&level=2).
## Exercise
Add a fourth batch `[500, 502]` and assert the returned scores list has length 4.
<details><summary>Show solution</summary> `let batches4 = [[200, 204, 404], [200, 500, 503], [400, 401, 200], [500, 502]]`</details>

```prpl
fn score_log_batch(values: int[]): int {
    let mut risk = 0
    for v in values {
        if v >= 500 { risk += 10 } else if v >= 400 { risk += 2 }
    }
    return risk
}

test `Bounded Parallel Loops with cap` {
    let batches = [[200, 204, 404], [200, 500, 503], [400, 401, 200]]
    let scores = for batch in batches cap 2 {
        yield score_log_batch(batch)
    }
    let total_risk = scores.sum()
    let max_batch = scores[1]
    assert(scores.len == 3 && scores == [2, 20, 4], `deterministic parallel cap loop preserves order`)
    assert(total_risk == 26 && max_batch == 20, `aggregated batch risk matches sum`)
    print(`scores={scores} total_risk={total_risk}`)
}
```

Output:

```text
scores=[2, 20, 4] total_risk=26
```

Verified test: `Bounded Parallel Loops with cap` (`feee53d7c2fb`).
