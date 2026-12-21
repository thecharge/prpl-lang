# Chapter 11: Testing, Property Tests, Formal Proofs, and Targets
PRPL separates runtime testing from formal mathematical proofs:

| Keyword / Decorator | What It Checks | Command |
| :--- | :--- | :--- |
| `test "name" { ... }` | Concrete unit, integration, or E2E assertions | `prpl test app.prpl` |
| `@property` / `--fuzz` | Hundreds of randomized inputs for edge cases | `prpl test --fuzz app.prpl` |
| `prove "name" { ... }` | Mathematical proof over **all** inputs via vendored Z3 | `prpl prove app.prpl` |

## Multi-Target Compilation
Compile the same `.prpl` file to native binaries, shared C libraries (`--shared`), WebAssembly, or OCI containers:
```bash
prpl build app.prpl -o app
prpl build --shared lib.prpl -o libapp.so
prpl build --target wasm32-wasip1 app.prpl -o app.wasm
prpl build --container app.prpl -o oci_bundle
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

test `Formal Invariants and Verified Clamping` {
    let lo = clamp_unit(-40)
    let mid = clamp_unit(42)
    let hi = clamp_unit(250)
    assert(lo == 0 && mid == 42 && hi == 100, `clamp_unit invariant holds`)
    print(`clamped={lo},{mid},{hi}`)
}
```

Output:

```text
clamped=0,42,100
```

Verified test: `Formal Invariants and Verified Clamping` (`e3560ea1a075`).
