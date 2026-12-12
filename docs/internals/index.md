# PRPL Internals Guide

```mermaid
flowchart LR
    n0["Frontend CST Pipeline"]
    n1["Typed SSA PIR"]
    n0 --> n1
    n2["Pure-MIT C11 Runtime"]
    n1 --> n2
    n3["Formal SMT and WASM-JIT"]
    n2 --> n3
```

## Chapters

- [Frontend CST Pipeline](01-frontend-cst.md).
- [Typed SSA PIR](02-typed-ssa-pir.md).
- [Pure-MIT C11 Runtime](03-c11-runtime.md).
- [Formal SMT and WASM-JIT](04-smt-and-wasm.md).
