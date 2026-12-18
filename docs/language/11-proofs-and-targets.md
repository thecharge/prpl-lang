# Chapter 11: Formal Proofs, Packages, and Multi-Target Builds
Pure functions support automated mathematical proofs using `prove` and the bundled Z3 SMT solver.
A proof covers the stated property under its assumptions. A timeout leaves the property unresolved.
Run these commands from the source checkout. Install Zig for the container build.

```bash
prpl prove examples/12_prove_smt.prpl
prpl build --target wasm32-wasip1 examples/16_wasm_target.prpl -o app.wasm
prpl build --container examples/18_rootless_container/main.prpl -o oci_bundle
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

test "Formal Invariants and Verified Clamping" {
    let lo = clamp_unit(-40)
    let mid = clamp_unit(42)
    let hi = clamp_unit(250)
    assert(lo == 0 && mid == 42 && hi == 100, "clamp_unit invariant holds")
    print("clamped={lo},{mid},{hi}")
}
```

Output:

```text
clamped=0,42,100
```

Verified test: `Formal Invariants and Verified Clamping` (`9b21772312bc`).
