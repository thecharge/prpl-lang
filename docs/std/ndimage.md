# `std/ndimage`

2D image Gaussian filtering and connected-component labeling.

## When to use

Use `std/ndimage` for denoising 2D grids and counting connected regions.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `gaussian_filter` | `ndimage.gaussian_filter(...)` | Standard `std/ndimage` member `gaussian_filter`. |
| `label` | `ndimage.label(...)` | Standard `std/ndimage` member `label`. |

## Errors, faults, and complexity

- **Errors and faults:** Empty grids or non-positive sigma values return `ValidationError`.
- **Complexity:** Filtering and labeling run in `O(rows * cols)` time.

## Runnable example

```prpl
use `std/ndimage`
let pixels = [[1.0, 0.0], [0.0, 1.0]]
let direct = ndimage.label(pixels, 4)
assert(direct.count == 2, `finds two 4-connected regions`)
print(direct.count)
```

Back to [Standard Library Index](index.md).
