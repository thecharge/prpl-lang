# `std/spatial`

Pairwise distance matrices (`cdist`) and KD-tree nearest-neighbor queries (`kdtree`).

## When to use

Use `std/spatial` for geometric clustering and nearest-neighbor search.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `cdist` | `spatial.cdist(...)` | Standard `std/spatial` member `cdist`. |
| `kdtree` | `spatial.kdtree(...)` | Standard `std/spatial` member `kdtree`. |

## Errors, faults, and complexity

- **Errors and faults:** Mismatched point dimensions return `ValidationError`.
- **Complexity:** KD-tree build runs in `O(n log n)`. Queries average `O(log n)`.

## Runnable example

```prpl
use `std/spatial`
let d = spatial.cdist([[0.0, 0.0]], [[3.0, 4.0]])
assert(d[0][0] == 5.0, `Euclidean distance of (3, 4) is 5`)
print(d[0][0])
```

Back to [Standard Library Index](index.md).
