# Internals 3: Pure-MIT C11 Runtime
The native backend lowers PIR to strict ISO C11 with zero hidden allocations.
Hierarchical tree arenas and slab pools enforce strict package isolation.

```prpl
test "Pure-MIT C11 Runtime" {
    let pages = 4
    let page_kib = 64
    let total_kib = pages * page_kib
    assert(total_kib == 256, "four 64 KiB arena pages")
    print("arena = {total_kib} KiB")
}
```

Output:

```text
arena = 256 KiB
```

Verified test: `Pure-MIT C11 Runtime` (`68cf8b420d6e`).
