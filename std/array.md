# `std/array`

N-dimensional numeric arrays with vectorized math, views, quantization, and deterministic RNG.

## When to use

Use `std/array` for dense numeric matrices, statistics, or vectorized math.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `quantize_sq8` | `array.quantize_sq8(...)` | Standard `std/array` member `quantize_sq8`. |
| `save` | `array.save(...)` | Standard `std/array` member `save`. |
| `load` | `array.load(...)` | Standard `std/array` member `load`. |
| `sum` | `array.sum(...)` | Standard `std/array` member `sum`. |
| `mean` | `array.mean(...)` | Standard `std/array` member `mean`. |
| `var` | `array.var(...)` | Standard `std/array` member `var`. |
| `std` | `array.std(...)` | Standard `std/array` member `std`. |
| `min` | `array.min(...)` | Standard `std/array` member `min`. |
| `max` | `array.max(...)` | Standard `std/array` member `max`. |
| `argmin` | `array.argmin(...)` | Standard `std/array` member `argmin`. |
| `argmax` | `array.argmax(...)` | Standard `std/array` member `argmax`. |
| `cumsum` | `array.cumsum(...)` | Standard `std/array` member `cumsum`. |
| `quantile` | `array.quantile(...)` | Standard `std/array` member `quantile`. |
| `sort` | `array.sort(...)` | Standard `std/array` member `sort`. |
| `argsort` | `array.argsort(...)` | Standard `std/array` member `argsort`. |
| `unique` | `array.unique(...)` | Standard `std/array` member `unique`. |
| `dot` | `array.dot(...)` | Standard `std/array` member `dot`. |
| `matmul` | `array.matmul(...)` | Standard `std/array` member `matmul`. |
| `where` | `array.where(...)` | Standard `std/array` member `where`. |
| `concatenate` | `array.concatenate(...)` | Standard `std/array` member `concatenate`. |
| `stack` | `array.stack(...)` | Standard `std/array` member `stack`. |
| `add` | `array.add(...)` | Standard `std/array` member `add`. |
| `subtract` | `array.subtract(...)` | Standard `std/array` member `subtract`. |
| `multiply` | `array.multiply(...)` | Standard `std/array` member `multiply`. |
| `divide` | `array.divide(...)` | Standard `std/array` member `divide`. |
| `power` | `array.power(...)` | Standard `std/array` member `power`. |
| `abs` | `array.abs(...)` | Standard `std/array` member `abs`. |
| `sqrt` | `array.sqrt(...)` | Standard `std/array` member `sqrt`. |
| `sin` | `array.sin(...)` | Standard `std/array` member `sin`. |
| `cos` | `array.cos(...)` | Standard `std/array` member `cos`. |
| `exp` | `array.exp(...)` | Standard `std/array` member `exp`. |
| `log` | `array.log(...)` | Standard `std/array` member `log`. |
| `clip` | `array.clip(...)` | Standard `std/array` member `clip`. |
| `isnan` | `array.isnan(...)` | Standard `std/array` member `isnan`. |
| `isfinite` | `array.isfinite(...)` | Standard `std/array` member `isfinite`. |
| `astype` | `array.astype(...)` | Standard `std/array` member `astype`. |
| `ones` | `array.ones(...)` | Standard `std/array` member `ones`. |
| `full` | `array.full(...)` | Standard `std/array` member `full`. |
| `zeros_like` | `array.zeros_like(...)` | Standard `std/array` member `zeros_like`. |
| `zeros` | `array.zeros(...)` | Standard `std/array` member `zeros`. |
| `arange` | `array.arange(...)` | Standard `std/array` member `arange`. |
| `linspace` | `array.linspace(...)` | Standard `std/array` member `linspace`. |
| `meshgrid` | `array.meshgrid(...)` | Standard `std/array` member `meshgrid`. |
| `diag` | `array.diag(...)` | Standard `std/array` member `diag`. |
| `eye` | `array.eye(...)` | Standard `std/array` member `eye`. |
| `default_rng` | `array.default_rng(...)` | Standard `std/array` member `default_rng`. |
| `words` | `array.words(...)` | Standard `std/array` member `words`. |
| `uniform` | `array.uniform(...)` | Standard `std/array` member `uniform`. |
| `normal` | `array.normal(...)` | Standard `std/array` member `normal`. |
| `array` | `array.array(...)` | Standard `std/array` member `array`. |
| `asarray` | `array.asarray(...)` | Standard `std/array` member `asarray`. |
| `view` | `array.view(...)` | Standard `std/array` member `view`. |
| `transpose` | `array.transpose(...)` | Standard `std/array` member `transpose`. |
| `reverse` | `array.reverse(...)` | Standard `std/array` member `reverse`. |
| `reshape` | `array.reshape(...)` | Standard `std/array` member `reshape`. |
| `ravel` | `array.ravel(...)` | Standard `std/array` member `ravel`. |
| `slice` | `array.slice(...)` | Standard `std/array` member `slice`. |
| `take` | `array.take(...)` | Standard `std/array` member `take`. |
| `mask` | `array.mask(...)` | Standard `std/array` member `mask`. |
| `broadcast_to` | `array.broadcast_to(...)` | Standard `std/array` member `broadcast_to`. |
| `values` | `array.values(...)` | Standard `std/array` member `values`. |
| `assign` | `array.assign(...)` | Standard `std/array` member `assign`. |

## Errors, faults, and complexity

- **Errors and faults:** Shape or dtype mismatches return `ValidationError` or fault `F003`.
- **Complexity:** Elementwise ops run in `O(n)` time. Matrix multiplication runs in `O(n^3)`.

## Runnable example

```prpl
use `std/array`
let a = array.arange(0, 4, 1)
let b = array.ones([4], `i64`)
let c = array.add(a, b)
assert(array.values(c) == [1, 2, 3, 4], `elementwise add produces [1, 2, 3, 4]`)
print(array.values(c))
```

Back to [Standard Library Index](index.md).
