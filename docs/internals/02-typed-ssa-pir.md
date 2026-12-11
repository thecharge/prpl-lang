# Internals 2: Typed SSA PIR and Verification
Checked programs lower exhaustively into an arena-backed SSA IR called PIR.
PIR erases physical units after checking and tags every function as `Sync` or `MayWait`.
A mandatory verifier (`pir_verify`) checks dominance, regions, layouts, and defer bounds.

## PIR Lowering Flow
```mermaid
flowchart LR
    AST["Checked AST"] --> PIR["Typed PIR (PirModule)"]
    PIR --> SSA["Arena SSA (SsaModule)"]
    SSA --> Verify["verify_ssa_module (Dominance + Regions + <=64 Defers)"]
    Verify --> Backends["Target Backends"]
```

```prpl
test "Typed SSA PIR" {
    let a = 6
    let b = 7
    let product = a * b
    assert(product == 42, "ssa constant folding matches runtime")
    print("pir result = {product}")
}
```

Output:

```text
pir result = 42
```

Verified test: `Typed SSA PIR` (`75892c5966dd`).
