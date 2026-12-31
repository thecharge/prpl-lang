# Give imports local names
A report compares a configured limit with a live count.
A map stores the limit and a board holds the count. Both modules provide a function named `get`.
Use `as` to name each module for its job in this file.
> **Why PRPL does this:** Import aliases resolve module name collisions locally without changing package capabilities.
The first lookup reads the maximum number of requests. The second reads how many arrived.
Each lookup handles an absent key. Subtract the count from the limit to find the remaining allowance.
## Common Errors
Reusing the same alias for two imports fails with `E002`. Choose distinct local names.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvbWFwYCBhcyBsaW1pdHMKdXNlIGBzdGQvYm9hcmRgIGFzIGNvdW50ZXJzCmxldCBxID0gbGltaXRzLnNldChsaW1pdHMubmV3KCksIGB3ZXN0YCwgMTApCmxldCBiOiBCb2FyZDxpbnQ-ID0gY291bnRlcnMub3BlbigpCmNvdW50ZXJzLnB1dChiLCBgd2VzdGAsIDcpCmFzc2VydCgobGltaXRzLmdldChxLCBgd2VzdGApIG9yIDApIC0gKGNvdW50ZXJzLmdldChiLCBgd2VzdGApIG9yIDApID09IDMpCnByaW50KGBva2ApCg&level=2).
## Exercise
Add a second region `east` with limit `20` and `12` hits, then assert `8` remaining.
<details><summary>Show solution</summary> `let q2 = limits.set(quota, `east`, 20)`</details>

```prpl
use `std/board`

use `std/map`

use `std/map` as limits

use `std/board` as counters

test `Give imports local names` {
    let quota = limits.set(limits.new(), `west`, 10)
    let hits: Board<int> = counters.open()
    counters.put(hits, `west`, 7)
    let maximum = limits.get(quota, `west`) or 0
    let used = counters.get(hits, `west`) or 0
    let remaining = maximum - used
    let unknown = limits.get(quota, `north`) or 0
    assert(maximum == 10 && used == 7, `aliased map and board lookups succeed`)
    assert(remaining == 3 && unknown == 0, `remaining quota and missing default match`)
    print(`west has {remaining} requests left`)
}
```

Output:

```text
west has 3 requests left
```

Verified test: `Give imports local names` (`2f3bbbf8e206`).
