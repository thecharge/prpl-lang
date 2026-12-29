# `std/optimize`

Scalar root finding (`brentq`), unconstrained minimization, least squares, and curve fitting.

## When to use

Use `std/optimize` to solve nonlinear equations or fit model parameters.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `brentq` | `optimize.brentq(...)` | Standard `std/optimize` member `brentq`. |
| `minimize` | `optimize.minimize(...)` | Standard `std/optimize` member `minimize`. |
| `least_squares` | `optimize.least_squares(...)` | Standard `std/optimize` member `least_squares`. |
| `curve_fit` | `optimize.curve_fit(...)` | Standard `std/optimize` member `curve_fit`. |
| `root` | `optimize.root(...)` | Standard `std/optimize` member `root`. |

## Errors, faults, and complexity

- **Errors and faults:** Invalid brackets or non-convergent runs return `ValidationError`.
- **Complexity:** Iteration count depends on tolerance and function smoothness.

## Runnable example

```prpl
use `std/optimize`
fn f(x: float): float { return x * x - 4.0 }
let res = optimize.brentq(f, 0.0, 4.0, 1.0e-9, 64)
assert(round(res.root) == 2, `brentq finds root of x^2 - 4`)
print(round(res.root))
```

Back to [Standard Library Index](index.md).
