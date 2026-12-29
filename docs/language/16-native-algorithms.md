# Chapter 16: Native `std/sort` and `std/search` Algorithms
Use cache-friendly sorting and searching compiled directly to native C11 and LLVM SIMD loops.
## Built-In Algorithms and Complexity
| Algorithm | Function | Time Complexity | Best For |
| :--- | :--- | :--- | :--- |
| Parallel Radix | `sort.radix_parallel` | `O(n)` | Large integer arrays across cores |
| Stable Sort | `sort.stable` | `O(n log n)` | Preserving equal-key order |
| Top-K / Nth | `sort.topk`, `sort.nth` | `O(n)` average | Latency percentiles and anomaly alerts |
| Eytzinger Layout | `search.eytzinger_build`, `search.eytzinger` | `O(log n)` | L1-cache-friendly repeated lookups |
## Profile Native Builds
Compile with `--optimize` and inspect allocations or flamegraphs with `prpl profile`:
```bash
prpl build --optimize app.prpl -o app
prpl profile --native app.prpl
```
## Step-by-Step: Top-K Anomaly Detector and Eytzinger Index
1. Sort latency readings with `sort.radix_parallel` and verify with `sort.is_sorted`.
2. Select the median via `sort.nth` and top 3 spikes via `sort.topk`.
3. Build an Eytzinger index and compare its lookup against `search.binary`.
## Exercise
Find the top 2 readings from `raw` with `sort.topk(raw, 2)` and assert `[90, 80]`.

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
    assert(sort.is_sorted(sorted), `radix_parallel sorts ascending`)
    assert(median == 50, `nth selects exact median`)
    assert(top3 == [90, 80, 70], `topk returns highest three anomalies`)
    assert(bin_pos == 6 && sorted[bin_pos] == 70, `binary search finds exact index`)
    assert(eyt_pos > 0 && layout[eyt_pos] == 70, `eytzinger finds target key`)
    print(`sorted_median={median} top3={top3} eytzinger_pos={eyt_pos}`)
}
```

Output:

```text
sorted_median=50 top3=[90, 80, 70] eytzinger_pos=6
```

Verified test: `Native Parallel Radix Sort and Eytzinger Search` (`fddfce67c7af`).
