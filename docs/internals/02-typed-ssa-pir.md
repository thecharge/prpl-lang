# Internals 2: Typed SSA PIR
Checked programs lower into an arena-backed SSA representation called PIR.
PIR tags each function as `Sync` or `MayWait` before code generation.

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
