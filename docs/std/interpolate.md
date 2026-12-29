# `std/interpolate`

1D linear and shape-preserving cubic Hermite (`pchip`) interpolation.

## When to use

Use `std/interpolate` to estimate values between sampled sensor or curve points.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `linear` | `interpolate.linear(...)` | Standard `std/interpolate` member `linear`. |
| `pchip` | `interpolate.pchip(...)` | Standard `std/interpolate` member `pchip`. |

## Errors, faults, and complexity

- **Errors and faults:** Unsorted x-axes or mismatched array lengths return `ValidationError`.
- **Complexity:** Linear lookup runs in `O(log n)`. PCHIP setup runs in `O(n)`.

## Runnable example

```prpl
use `std/interpolate`
let y = interpolate.linear([0.0, 2.0], [2.0, 6.0], 1.0)
assert(y == 4.0, `midpoint of [2, 6] is 4`)
print(y)
```

Back to [Standard Library Index](index.md).
