# Chapter 10: Physical Units and Exact Decimal Math
Attach SI units (`<m>`, `<s>`, `<kg>`, `<m/s>`) directly to numbers.
The compiler verifies dimensional algebra at compile time and erases units at runtime.

## Why Exact Money Uses `std/decimal`
Binary floats (`0.1 + 0.2`) introduce rounding drift.
`std/decimal` uses explicit functions (`decimal.add`, `decimal.mul`, `decimal.round`) so money math is always exact base-10.
See [Types, Units, Decimal & ISO Conversions](../guides/types-and-conversions.html) for full invoice and physics calculators.

```prpl
test `Physical Unit Algebra` {
    let dist = 100.0<m>
    let elapsed = 10.0<s>
    let speed = dist / elapsed
    assert(speed == 10.0<m/s>, `meters divided by seconds equals m/s`)
    print(`speed={speed}`)
}
```

Output:

```text
speed=10.0 m/s
```

Verified test: `Physical Unit Algebra` (`fc9d81db1983`).
