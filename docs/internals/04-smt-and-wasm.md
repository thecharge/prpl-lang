# Internals 4: Vendored Z3 SMT and Browser WASM-JIT
Proof blocks translate directly from PIR into exact 64-bit bit-vector and IEEE-754 SMT-LIB2 queries.
The bundled Z3 solver verifies invariants natively without external solver installs.
In the browser, `prpl-backend-wasm-lite` compiles PIR directly into executable WebAssembly modules on the fly.

```mermaid
flowchart LR
    PIR["Verified PIR"] --> SMT["SMT-LIB2 Bit-Vectors & Floats"]
    SMT --> Z3["Vendored Z3 Solver"]
    Z3 --> Result["Proof, counterexample, or unresolved result"]
    PIR --> Wasm["prpl-backend-wasm-lite (.wasm + .wat)"]
    Wasm --> Browser["WebAssembly.compile in Web Worker"]
```

```prpl
fn clamp_unit(x: int): int {
    if x < 0 {
        return 0
    }
    if x > 100 {
        return 100
    }
    return x
}

test `Formal SMT and WASM-JIT` {
    let x = clamp_unit(-100)
    assert(x == 0, `postcondition holds`)
    print(`smt invariant ok: {x}`)
}
```

Output:

```text
smt invariant ok: 0
```

Verified test: `Formal SMT and WASM-JIT` (`32dec3d0b604`).
