# Internals 2: Typed SSA PIR and Optimizer
Checked AST modules lower exhaustively into an arena-backed SSA IR called PIR (`prpl-pir`).
PIR erases physical units after checking and tags every function as `Sync` or `MayWait`.
A mandatory verifier checks dominance, region lifetimes, and defer bitmask bounds before optimization.

```mermaid
flowchart LR
    AST["Checked AST"] --> PIR["Typed PIR (PirModule)"]
    PIR --> SSA["Arena SSA (SsaModule)"]
    SSA --> Verify["verify_ssa_module (Dominance + Regions + <=64 Defers)"]
    Verify --> Opt["prpl-opt (Inline, Escape, Bounds, Stream Fusion)"]
    Opt --> Backends["Native C11 / LLVM / Cranelift / GPU / WASM"]
```

```prpl
test `Typed SSA PIR` {
    let a = 6
    let b = 7
    let product = a * b
    assert(product == 42, `ssa constant folding matches runtime`)
    print(`pir result = {product}`)
}
```

Output:

```text
pir result = 42
```

Verified test: `Typed SSA PIR` (`2ef64c975808`).
