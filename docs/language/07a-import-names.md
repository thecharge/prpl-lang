# Give imports local names
A report compares a configured limit with a live count.
A map stores the limit and a board holds the count. Both modules provide a function named `get`.
Use `as` to name each module for its job in this file.

The first lookup reads the maximum number of requests. The second reads how many arrived.
Each lookup handles an absent key. Subtract the count from the limit to find the remaining allowance.
Renaming either import leaves its package path and required permissions unchanged.

```prpl
use `std/map` as limits

use `std/board` as counters

test `Give imports local names` {
    let quota = limits.set(limits.new(), `west`, 10)
    let hits: Board<int> = counters.open()
    counters.put(hits, `west`, 7)
    let maximum = limits.get(quota, `west`) or 0
    let used = counters.get(hits, `west`) or 0
    let remaining = maximum - used
    assert(remaining == 3)
    print(`west has {remaining} requests left`)
}
```

Output:

```text
west has 3 requests left
```

Verified test: `Give imports local names` (`0503359a3cef`).
