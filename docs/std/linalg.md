# `std/linalg`

Dense linear algebra: `solve`, `det`, `norm`, `cholesky`, `qr`, `svd`, `lstsq`, and `eigh`.

## When to use

Use `std/linalg` to solve linear systems and matrix factorizations.
For SIMD `i8` dot products, use the built-in `dot_i8(a, b)`.
For dense vector or matrix products, use `num.dot` or `num.matmul` in `std/num`.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `solve` | `linalg.solve(...)` | Standard `std/linalg` member `solve`. |
| `det` | `linalg.det(...)` | Standard `std/linalg` member `det`. |
| `norm` | `linalg.norm(...)` | Standard `std/linalg` member `norm`. |
| `cholesky` | `linalg.cholesky(...)` | Standard `std/linalg` member `cholesky`. |
| `qr` | `linalg.qr(...)` | Standard `std/linalg` member `qr`. |
| `svd` | `linalg.svd(...)` | Standard `std/linalg` member `svd`. |
| `lstsq` | `linalg.lstsq(...)` | Standard `std/linalg` member `lstsq`. |
| `eigh` | `linalg.eigh(...)` | Standard `std/linalg` member `eigh`. |

## Errors, faults, and complexity

- **Errors and faults:** Singular or non-square matrices return `ValidationError`.
- **Complexity:** Matrix factorizations run in `O(n^3)` time.

## Runnable example

```prpl
use `std/linalg`
let a = [[2.0, 0.0], [0.0, 4.0]]
let d = linalg.det(a)
assert(d == 8.0, `determinant of diag(2, 4) is 8`)
print(d)
```

Back to [Standard Library Index](index.md).
