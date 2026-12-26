# Chapter 16: Native `std/sort` and `std/search` Algorithms
Use built-in cache-friendly sorting and searching compiled directly to native C11 and SIMD loops.

## Built-In Algorithms

| Module | Functions | Strengths |
| :--- | :--- | :--- |
| `std/sort` | `radix`, `radix_parallel`, `stable`, `unstable`, `topk`, `nth` | Multi-core MSD+LSD radix sort and O(n) selection |
| `std/search` | `binary`, `lower_bound`, `upper_bound`, `interp` | Branchless bounds and interpolation search |
| Cache Layouts | `eytzinger_build`, `eytzinger`, `btree_build`, `btree` | L1-resident layouts with hardware prefetch |

## Step-by-Step: Sort and Query Without External Crates
1. Sort numeric arrays with `sort.radix_parallel` and select order statistics with `sort.nth`.
2. Build a cache-friendly `search.eytzinger_build` layout for fast repeated lookups.
3. Verify identical results across the VM and native C11 builds.

```prpl
use `std/sort`

use `std/search`

test `Native Parallel Radix Sort and Eytzinger Search` {
    let raw = [90, 10, 50, 30, 70, 20, 80, 40, 60]
    let sorted = sort.radix_parallel(raw)
    let median = sort.nth(raw, 4)
    let layout = search.eytzinger_build(sorted)
    let pos = search.eytzinger(layout, 70)
    assert(sort.is_sorted(sorted), `radix_parallel sorts ascending`)
    assert(median == 50, `nth selects exact median`)
    assert(pos > 0 && layout[pos] == 70, `eytzinger finds target key`)
    print(`sorted_median={median} eytzinger_pos={pos}`)
}
```

Output:

```text
sorted_median=50 eytzinger_pos=6
```

Verified test: `Native Parallel Radix Sort and Eytzinger Search` (`e8e08f7585ab`).
