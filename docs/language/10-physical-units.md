# Chapter 10: Physical Units and Native `Decimal` Math
Attach SI units (`<m>`, `<s>`, `<kg>`, `<m/s>`) directly to floats.
The compiler checks dimensional algebra at compile time and erases units at runtime.
> **Why PRPL does this:** Compile-time SI units prevent unit-conversion crashes while base-10 decimals eliminate binary rounding drift in finance.
## First-Class `Decimal` Literals and Financial Rounding
Suffix exact base-10 numbers with `d` (`19.99d`, `10d`) or convert with `decimal(x)`.
Use `+`, `-`, `*`, `/`, `^`, and comparisons directly without boilerplate calls.
Round invoice totals to currency precision using `decimal.round(val, 2)`.
## Common Errors
Adding mismatched units (`10.0<m> + 5.0<s>`) fails at compile time with `E005`.
## Step-by-Step: Kinematics and Multi-Line Taxed Invoice
1. Compute speed (`<m/s>`) and acceleration (`<m/s^2>`) with checked SI units.
2. Sum invoice line items in exact `decimal` and apply 8% tax.
3. Round the final invoice to two decimal places with `decimal.round`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=bGV0IHNwZWVkID0gMjUwLjA8bT4gLyAyNS4wPHM-CmFzc2VydChzcGVlZCA9PSAxMC4wPG0vcz4pCmxldCB0b3RhbCA9IDE5Ljk5ZCAqIDIKYXNzZXJ0KHRvdGFsID09IDM5Ljk4ZCkKcHJpbnQoYHtzcGVlZH0ge3RvdGFsfWApCg&level=2).
## Exercise
Compute `250.0<m> / 25.0<s>` and assert `10.0<m/s>`.
<details><summary>Show solution</summary> `let speed = 250.0<m> / 25.0<s>; assert(speed == 10.0<m/s>)`</details>

```prpl
use `std/decimal`

test `Physical Units and Native Decimal Equations` {
    let dist = 100.0<m>
    let elapsed = 10.0<s>
    let speed = dist / elapsed
    let accel = speed / 2.0<s>
    let exact = 0.10d + 0.20d
    let subtotal = (19.99d * 3) + (4.50d * 2)
    let taxed = subtotal * (1 + 0.08d)
    let rounded = decimal.round(`{taxed}`, 2) or `err`
    let quad = 1.5d + 2.5d ^ 2
    assert(speed == 10.0<m/s> && accel == 5.0<m/s^2>, `dimensional algebra checked at compile time`)
    assert(exact == 0.3d && quad == 7.75d, `exact base-10 arithmetic without drift`)
    assert(subtotal == 68.97d && rounded == `74.49`, `multi-line taxed invoice rounded cleanly`)
    print(`speed={speed} accel={accel} subtotal={subtotal} rounded={rounded}`)
}
```

Output:

```text
speed=10.0 m/s accel=5.0 m/s^2 subtotal=68.97 rounded=74.49
```

Verified test: `Physical Units and Native Decimal Equations` (`16951faaa7a9`).
