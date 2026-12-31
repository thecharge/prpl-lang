# Chapter 11: Testing, Property Tests, Fuzzing, SMT Proofs, and Targets
PRPL builds four verification layers directly into the compiler.
> **Why PRPL does this:** Built-in testing, fuzzing, and vendored Z3 proofs verify safety invariants without external frameworks.
| Layer | What It Checks | Command |
| :--- | :--- | :--- |
| `test` | Unit, integration, or E2E assertions | `prpl test app.prpl` |
| `test ... for` | Parameterized table and property tests | `prpl test app.prpl` |
| `--fuzz` | Type-driven boundary fuzzing | `prpl test --fuzz app.prpl` |
| `prove` | Formal SMT proof over all inputs (vendored Z3) | `prpl prove app.prpl` |
## Formal SMT Proof Example
Discharge invariants over all integer inputs with `prove`, `any()`, and `assume(...)`:
```prpl
prove `clamp_unit always stays within 0..=100` {
    let x: int = any()
    let y = clamp_unit(x)
    assert(y >= 0 && y <= 100)
}
```
## Common Errors
Using `prove` in a Level 1 package fails with `E030`. Set `level = 2` in `pkg.toml` or pass `--level 2`.
## Security, Mutation, and Multi-Target Builds
Run `prpl sec app.prpl` for AppSec taint checks and `prpl mutate app.prpl` for mutation testing.
Compile one source file to native, shared C ABI, WASM, GPU, or OCI container:
```bash
prpl build app.prpl -o app
prpl build --shared lib.prpl -o libapp.so
prpl build --target wasm32-wasip1 app.prpl -o app.wasm
prpl build --container app.prpl -o oci_bundle
```
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=Zm4gY2xhbXBfdW5pdCh4OiBpbnQpOiBpbnQgeyBpZiB4IDwgMCB7IHJldHVybiAwIH0gZWxzZSBpZiB4ID4gMTAwIHsgcmV0dXJuIDEwMCB9IHJldHVybiB4IH0KYXNzZXJ0KGNsYW1wX3VuaXQoLTEwMDApID09IDAgJiYgY2xhbXBfdW5pdCgxMDAwKSA9PSAxMDApCnByaW50KGBva2ApCg&level=2).
## Exercise
Add a boundary case for `-1000` and `1000` and assert `clamp_unit` stays within `0..=100`.
<details><summary>Show solution</summary> `assert(clamp_unit(-1000) == 0 && clamp_unit(1000) == 100)`</details>

```prpl
fn clamp_unit(x: int): int {
    if x < 0 { return 0 }
    if x > 100 { return 100 }
    return x
}

test `Formal Invariants and Verified Clamping` {
    let cases = [{ input: -40, expected: 0 }, { input: 0, expected: 0 }, { input: 42, expected: 42 }, { input: 100, expected: 100 }, { input: 250, expected: 100 }]
    for c in cases {
        let got = clamp_unit(c.input)
        assert(got == c.expected, `clamp_unit matches expected boundary`)
        assert(got >= 0 && got <= 100, `clamp_unit postcondition holds`)
        assert(clamp_unit(got) == got, `clamp_unit is idempotent`)
    }
    print(`verified_cases={cases.len} bounds=0..100`)
}
```

Output:

```text
verified_cases=5 bounds=0..100
```

Verified test: `Formal Invariants and Verified Clamping` (`96186cae6c68`).
