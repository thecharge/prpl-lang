# `std/integrate`

Adaptive numerical quadrature (`quad`) and initial-value ODE solver (`solve_ivp`).

## When to use

Use `std/integrate` for definite integrals and ordinary differential equations.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `quad` | `integrate.quad(...)` | Standard `std/integrate` member `quad`. |
| `solve_ivp` | `integrate.solve_ivp(...)` | Standard `std/integrate` member `solve_ivp`. |

## Errors, faults, and complexity

- **Errors and faults:** Non-finite tolerances or invalid step bounds return `ValidationError`.
- **Complexity:** Scales with adaptive subdivisions up to the requested step budget.

## Runnable example

```prpl
use `std/integrate`
fn constant_two(t: float): float { return 2.0 }
let area = integrate.quad(constant_two, 0.0, 3.0, 1.0e-9, 32)
assert(round(area.value) == 6, `integral of 2 over [0,3] is 6`)
print(round(area.value))
```

Back to [Standard Library Index](index.md).
