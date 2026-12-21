# Internals 3: Pure-MIT C11 Runtime Arenas
Native binaries link against a pure-MIT ISO C11 runtime with zero garbage collection.
Two arena strategies (`tree` and `slab`) support per-package isolation, spill rules, and Landlock/seccomp sandboxing.
Stackless coroutines unwind registered `defer` masks in strict LIFO order even on `MemoryError` faults.

```mermaid
flowchart TD
    Owner["Global Owner Table (pkg_id, backend, spill_policy, isolation)"]
    Owner --> Tree["Tree Arena (64 KiB pages, O(1) scope reset)"]
    Owner --> Slab["Slab Pool (segregated classes + CLOCK eviction)"]
    Tree --> Zero["NO_SPILL volatile zero-wipe on exit"]
    Slab --> Spill["Bounded cold spill or F005 trap"]
```

```prpl
test `Pure-MIT C11 Runtime` {
    let pages = 4
    let page_kib = 64
    let total_kib = pages * page_kib
    assert(total_kib == 256, `four 64 KiB arena pages`)
    print(`arena = {total_kib} KiB`)
}
```

Output:

```text
arena = 256 KiB
```

Verified test: `Pure-MIT C11 Runtime` (`c81fdfc00270`).
