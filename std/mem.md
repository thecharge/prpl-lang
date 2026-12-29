# `std/mem`

Zero-GC memory ceiling enforcement (`mem.limit`) and live heap/RSS telemetry.

## When to use

Use `std/mem` to cap allocations inside hot paths or inspect memory footprints.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `limit` | `mem.limit(bytes: int, body: fn(): T): T or MemoryError` | Run a block inside a byte budget. Write `mem.limit(14<MB>) { ... }` with the block after the. |
| `used` | `mem.used(): int` | Current live bytes inside the active region. |
| `peak` | `mem.peak(): int` | Peak allocated bytes observed so far. |
| `rss_bytes` | `mem.rss_bytes(): int` | Current OS process resident set size in bytes. |
| `MemoryError` | `mem.MemoryError(...)` | Standard `std/mem` member `MemoryError`. |

## Errors, faults, and complexity

- **Errors and faults:** Exceeding `mem.limit(...)` returns `MemoryError`.
- **Complexity:** Telemetry reads run in `O(1)` time.

## Runnable example

```prpl
use `std/mem`
let v = mem.limit(4<MB>) {
    return 42
} or 0
assert(v == 42 && mem.peak() >= mem.used(), `mem.limit and counters work`)
print(v)
```

Back to [Standard Library Index](index.md).
