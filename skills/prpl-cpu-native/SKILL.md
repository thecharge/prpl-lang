---
name: prpl-cpu-native
description: Compile PRPL to C11 and LLVM binaries with SIMD, columnar layouts, PCO ledgers, and OTel.
---

# PRPL Native CPU Backends (C11 and LLVM)

PRPL compiles to zero-GC native binaries via C11 or LLVM with SIMD auto-vectorization and `SoA` 32B alignment.

## Build and Profiling Flags

- `prpl build --backend c11 app.prpl -o app` (default native C11).
- `prpl build --backend llvm --optimize --tree-shake app.prpl -o app` (LLVM SIMD).
- `--emit-pco` writes a `PcoLedger` proof-carrying optimization receipt.
- `prpl profile --native --otel stdout app.prpl` profiles wall timings, slab slots, and OTel spans.

## Native Performance Primitives

- Use `sort.topk(xs, k)` (`std/sort`) for bounded selection and `dot_i8(a, b)` for SIMD dot products.

```prpl
use `std/sort`

let top3 = sort.topk([9, 2, 7, 1, 5], 3)
assert(top3 == [9, 7, 5], `bounded topk selection`)
let score = dot_i8([1, 2, 3], [4, 5, 6])
assert(score == 32, `SIMD i8 dot product`)
```

## Rules

- ALWAYS keep pure hot loops free of hidden mutation (`E018`).
- NEVER skip parity tests between `--vm` and native `--backend c11|llvm`.
