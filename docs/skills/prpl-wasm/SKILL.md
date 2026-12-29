---
name: prpl-wasm
description: Target wasm-lite 309-byte emitters, WASI Preview 1, and browser WASM runtimes with step and memory bounds.
---

# PRPL WebAssembly Backends

PRPL targets ultra-small `wasm-lite` modules (down to 309 B), `wasm32-wasip1`, and the Browser WASM VM/JIT.
Keep browser modules pure (`fs = "none"`, `exec = false`, `net = false`) in `pkg.toml`.

## Target Commands and Sandbox Bounds

- `prpl build --backend wasm-lite app.prpl -o app.wasm` (minimal 309-byte compute emitter).
- `prpl build --target wasm32-wasip1 app.prpl -o app.wasm` (standard WASI Preview 1).
- Bound linear memory with `mem.limit` and use host step budgets (`fuel`) for untrusted browser workloads.

```prpl
use `std/mem`

@allow_mutation(`iterative fibonacci loop`)
fn fib(n: int): int {
    let mut a = 0
    let mut b = 1
    for _ in 0..n {
        let next = a + b
        a = b
        b = next
    }
    return a
}

let f10 = mem.limit(1<MB>) {
    return fib(10)
} or -1
assert(f10 == 55, `bounded wasm compute`)
```

## Rules

- ALWAYS test pure logic with `prpl test --vm` before emitting WASM artifacts.
- NEVER assume host filesystem or `std/os` access inside browser or `wasm-lite` targets.
