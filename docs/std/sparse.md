# `std/sparse`

Compressed Sparse Row (`csr`) matrices, sparse `matvec`, and Conjugate Gradient (`cg`).

## When to use

Use `std/sparse` for large mostly-zero linear systems.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `csr` | `sparse.csr(...)` | Standard `std/sparse` member `csr`. |
| `matvec` | `sparse.matvec(...)` | Standard `std/sparse` member `matvec`. |
| `cg` | `sparse.cg(...)` | Standard `std/sparse` member `cg`. |

## Errors, faults, and complexity

- **Errors and faults:** Dimension mismatches or non-convergent solves return `ValidationError`.
- **Complexity:** Sparse `matvec` runs in `O(nnz)` time.

## Runnable example

```prpl
use `std/sparse`
let m = sparse.csr(2, 2, [0, 1], [0, 1], [2.0, 3.0])
let y = sparse.matvec(m, [4.0, 5.0])
assert(y == [8.0, 15.0], `CSR matvec multiplies diagonal entries`)
print(y)
```

Back to [Standard Library Index](index.md).
