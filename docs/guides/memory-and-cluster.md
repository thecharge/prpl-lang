# Memory Model, Backends, and `cluster.toml` Guide

PRPL has no garbage collector.
Every scope allocates memory in a bounded region and resets it in `O(1)` time on exit.

## Visual Architecture: Scoped Arenas and Swappable Backends

![PRPL Scoped Arena Memory Model and Swappable Backends](memory-architecture.svg)

## What `mem.limit` Bounds

`mem.limit(14<MB>)` bounds **all managed allocations** inside the block: strings, lists, records, JSON documents, and temporary buffers.
It does not only bound scalar variables.
If allocations exceed the ceiling, PRPL runs registered `defer` blocks and returns `MemoryError.Full(needed, limit)`.
Handle that failure cleanly with `or`:

```prpl
use `std/mem`

let total = mem.limit(14<MB>) {
    let mut acc = 0
    for i in 1..=100 {
        acc += i
    }
    return acc
} or 0
```

An unhandled overflow traps cleanly with fault `F005` (exit code `2`) instead of crashing with an OS OOM kill.

## What Are `Ring` and `Board`?

- **`Ring<T>`** (`queue.ring(N)`): A fixed-capacity circular queue. Pushing past capacity overwrites the oldest entry in `O(1)` time. Use it for rolling metrics, logs, and recent events.
- **`Board<T>`** (`` board.open(`name`) ``): A thread-safe MVCC key-value store shared across workers. Readers never block writers.

## Swapping Memory Backends and Disk Spill (`pkg.toml`)

Every package can declare its memory contract under `[memory]` in `pkg.toml`.
You never rewrite application code to switch backends.

| Field | Allowed Values | Purpose |
| :--- | :--- | :--- |
| `preferred` | `"tree"`, `"slab"`, `"auto"`, `"fixed_slab"` | Default allocator for this package |
| `supported` | List of backend names | Backends the package allows |
| `spill_policy` | `"allow"`, `"forbid"`, `"pin_only"` | Whether cold pages may spill to temp disk when full |
| `isolation` | `"shared_owner_table"`, `"isolated_arena"` | Keeps package allocations isolated in a private arena |
| `zero_storage_safe` | `true` or `false` | Requires zero-storage streaming compliance |
| `pointer_bits` | `"any"`, `32`, or `64` | Constrains target pointer width |

Use `spill_policy = "forbid"` for secrets or cryptographic keys so data never touches temporary disk files.

## Deployment Overrides (`cluster.toml`)

Operators override backends and budgets per deployment in `cluster.toml`.
The compiler validates `cluster.toml` against every package's `[memory]` contract at build time (`E049`).

```toml
[memory]
backend = "tree"
budget = "14MB"
spill = "allow"

[memory.packages]
crypto_vault = { backend = "slab", spill = "forbid", isolation = "isolated_arena" }
```

See [examples/06_memory_backends/cluster.toml](../../examples/06_memory_backends/cluster.toml) for a runnable multi-backend example.
