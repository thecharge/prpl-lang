# `std/decimal`

Exact base-10 arithmetic, parsing, comparison, and currency rounding with zero float drift.

## When to use

Use `std/decimal` for invoices, ledgers, tax calculations, and exact decimal rounding.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `parse` | `decimal.parse(raw: text): text or ValidationError` | Parse and validate an exact base-10 decimal string. |
| `add` | `decimal.add(a: text, b: text): text or ValidationError` | Add two exact base-10 decimals without IEEE-754 float drift. |
| `sub` | `decimal.sub(a: text, b: text): text or ValidationError` | Subtract two exact base-10 decimals. |
| `mul` | `decimal.mul(a: text, b: text): text or ValidationError` | Multiply two exact base-10 decimals. |
| `div` | `decimal.div(a: text, b: text, scale: int): text or ValidationError` | Divide two exact decimals rounded half-away-from-zero to `scale` digits. |
| `round` | `decimal.round(raw: text, scale: int): text or ValidationError` | Round an exact decimal half-away-from-zero to `scale` fractional digits. |
| `cmp` | `decimal.cmp(a: text, b: text): int or ValidationError` | Compare two exact decimals numerically (`-1`, `0`, or `1`). |
| `from_int` | `decimal.from_int(n: int): text` | Convert a 64-bit integer to an exact decimal string. |
| `to_float` | `decimal.to_float(raw: text): float or ValidationError` | Convert an exact decimal string to a 64-bit float. |

## Errors, faults, and complexity

- **Errors and faults:** Division by zero or malformed decimal strings return `ValidationError`.
- **Complexity:** Operations run in `O(1)` time on fixed-precision decimal values.

## Runnable example

```prpl
use `std/decimal`
let sum = decimal.add(`0.10`, `0.20`) or exit `add failed`
let share = decimal.div(`100.00`, `3`, 2) or exit `div failed`
assert(sum == `0.30` && share == `33.33`, `exact base-10 arithmetic`)
print(sum, share)
```

Back to [Standard Library Index](index.md).
