# `std/path`

Cross-platform path joining, normalization, extension inspection, and relative resolution.

## When to use

Use `std/path` instead of manual string concatenation for filesystem paths.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `join` | `path.join(...)` | Standard `std/path` member `join`. |
| `dirname` | `path.dirname(...)` | Standard `std/path` member `dirname`. |
| `basename` | `path.basename(...)` | Standard `std/path` member `basename`. |
| `ext` | `path.ext(...)` | Standard `std/path` member `ext`. |
| `stem` | `path.stem(...)` | Standard `std/path` member `stem`. |
| `normalize` | `path.normalize(...)` | Standard `std/path` member `normalize`. |
| `is_abs` | `path.is_abs(...)` | Standard `std/path` member `is_abs`. |
| `relative` | `path.relative(...)` | Standard `std/path` member `relative`. |
| `split` | `path.split(...)` | Standard `std/path` member `split`. |
| `with_ext` | `path.with_ext(...)` | Standard `std/path` member `with_ext`. |
| `sep` | `path.sep(...)` | Standard `std/path` member `sep`. |

## Errors, faults, and complexity

- **Errors and faults:** Pure string operations never fail on valid UTF-8 text.
- **Complexity:** All path functions run in `O(n)` over path length.

## Runnable example

```prpl
use `std/path`
let full = path.join(`docs`, `std/index.md`)
assert(path.basename(full) == `index.md` && path.ext(full) == `md`, `extracts name and ext`)
print(full)
```

Back to [Standard Library Index](index.md).
