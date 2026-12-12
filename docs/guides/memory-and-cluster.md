# Memory Backends and `cluster.toml` Guide

PRPL manages memory with scoped regions instead of a garbage collector.
Every block frees its local region in O(1) time when execution leaves that scope.

## Bounded Memory with `mem.limit`

Use `mem.limit` with a PRPL unit literal to enforce an exact byte ceiling.
You can pass a trailing block directly and handle overflow cleanly with `or`.

```prpl
use "std/mem"

let total = mem.limit(14<MB>) {
    let mut acc = 0
    for i in 1..=100 {
        acc += i
    }
    return acc
} or exit "memory budget exceeded"
```

If allocations exceed the limit, PRPL unwinds registered `defer` blocks and returns `MemoryError.Full(needed, limit)`.
An unhandled limit overflow traps cleanly with runtime fault `F005` and exit code `2`.

## Package Memory Contracts (`pkg.toml`)

Every package can declare its memory guarantees under `[memory]` in `pkg.toml`.

| Field | Allowed Values | Purpose |
| :--- | :--- | :--- |
| `preferred` | `"tree"`, `"slab"`, `"auto"`, `"fixed_slab"` | Advisory allocator preference |
| `supported` | List of backend names | Backends the package supports safely |
| `spill_policy` | `"allow"`, `"forbid"`, `"pin_only"` | Controls whether cold pages may spill to disk |
| `isolation` | `"shared_owner_table"`, `"isolated_arena"` | Keeps package allocations isolated in a private arena |
| `zero_storage_safe` | `true` or `false` | Requires zero-storage streaming compliance |
| `pointer_bits` | `"any"`, `32`, or `64` | Constrains target pointer width |

Packages with `spill_policy = "forbid"` never spill secrets to disk and zero-wipe pages on exit.

## Deployment Overrides (`cluster.toml`)

Operators configure runtime memory behavior per deployment using `cluster.toml`.
The compiler validates `cluster.toml` against every package's `[memory]` contract (`E049`).

```toml
[memory]
default_backend = "tree"
max_rss = "14MB"
spill_dir = "/tmp/prpl-spill"

[packages.crypto_vault]
backend = "slab"
spill_policy = "forbid"
isolation = "isolated_arena"
```

See [examples/06_memory_backends/cluster.toml](../../examples/06_memory_backends/cluster.toml) for a runnable multi-backend example.
