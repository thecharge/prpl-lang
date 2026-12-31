# Chapter 16: Native `std/sort` and `std/search` Algorithms
Use cache-friendly sorting and searching compiled directly to native C11 and LLVM SIMD loops.
> **Why PRPL does this:** Built-in radix sort and Eytzinger search deliver predictable cache-line performance without manual pointer math.
## Built-In Algorithms and Complexity
| Algorithm | Function | Time Complexity | Best For |
| :--- | :--- | :--- | :--- |
| Parallel Radix | `sort.radix_parallel` | `O(n)` | Large integer arrays across cores |
| Stable Sort | `sort.stable` | `O(n log n)` | Preserving equal-key order |
| Top-K / Nth | `sort.topk`, `sort.nth` | `O(n)` average | Latency percentiles and anomaly alerts |
| Eytzinger Layout | `search.eytzinger_build`, `search.eytzinger` | `O(log n)` | L1-cache-friendly repeated lookups |
## Common Errors
Running `search.binary` or `search.eytzinger_build` on an unsorted list returns wrong indices. Sort first with `sort.radix_parallel`.
Compile with `prpl build --optimize app.prpl -o app` and profile via `prpl profile --native app.prpl`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvc29ydGAKbGV0IHJhdyA9IFs5MCwgMTAsIDUwLCAzMCwgNzAsIDIwLCA4MCwgNDAsIDYwXQpsZXQgdG9wMiA9IHNvcnQudG9wayhyYXcsIDIpCmFzc2VydCh0b3AyID09IFs5MCwgODBdKQpwcmludCh0b3AyKQo&level=3).
## Exercise
Find the top 2 readings from `raw` with `sort.topk(raw, 2)` and assert `[90, 80]`.
<details><summary>Show solution</summary> `let top2 = sort.topk(raw, 2); assert(top2 == [90, 80])`</details>

```prpl
use `std/sort`

use `std/search`

test `Native Parallel Radix Sort and Eytzinger Search` {
    let raw = [90, 10, 50, 30, 70, 20, 80, 40, 60]
    let sorted = sort.radix_parallel(raw)
    let median = sort.nth(raw, 4)
    let top3 = sort.topk(raw, 3)
    let bin_pos = search.binary(sorted, 70)
    let layout = search.eytzinger_build(sorted)
    let eyt_pos = search.eytzinger(layout, 70)
    assert(sort.is_sorted(sorted) && median == 50 && top3 == [90, 80, 70], `radix_parallel, nth, and topk`)
    assert(bin_pos == 6 && sorted[bin_pos] == 70 && eyt_pos > 0 && layout[eyt_pos] == 70, `binary and eytzinger search`)
    print(`sorted_median={median} top3={top3} eytzinger_pos={eyt_pos}`)
}
```

Output:

```text
sorted_median=50 top3=[90, 80, 70] eytzinger_pos=6
```

Verified test: `Native Parallel Radix Sort and Eytzinger Search` (`61ec403e4c6a`).
