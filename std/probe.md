# `std/probe`

Deterministic execution step and allocation byte counters for profiling and budgets.

## When to use

Use `std/probe` to measure instruction steps and allocated bytes in tests.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `steps` | `probe.steps(): int` | Exact executed steps counter. |
| `bytes` | `probe.bytes(): int` | Exact allocated bytes counter. |

## Errors, faults, and complexity

- **Errors and faults:** Never fails at runtime.
- **Complexity:** Counter reads run in `O(1)` time.

## Runnable example

```prpl
use `std/probe`
let s0 = probe.steps()
let b0 = probe.bytes()
assert(s0 >= 0 && b0 >= 0, `probe counters are non-negative`)
print(s0, b0)
```

Back to [Standard Library Index](index.md).
