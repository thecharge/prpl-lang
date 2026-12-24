# Chapter 10: Physical Units and Native `Decimal` Math
Attach SI units (`<m>`, `<s>`, `<kg>`, `<m/s>`) directly to floats.
The compiler verifies dimensional algebra at compile time and erases units at runtime.

## First-Class `Decimal` Literals and Native Math
Suffix exact base-10 numbers with `d` (`19.99d`, `10d`) or cast with `decimal(x)`.
Use `+`, `-`, `*`, `/`, `^`, and comparisons directly—no `.add` or `.mul` boilerplate.
Mixed expressions like `a + b^2` widen `int` and `float` to `decimal` automatically.

## Step-by-Step: Units and Exact Financial Math
1. Divide `100.0<m>` by `10.0<s>` to produce `10.0<m/s>`.
2. Compute exact invoice totals and `a + b^2` using `d` literals.
3. Verify `0.10d + 0.20d == 0.3d` with zero floating-point drift.

```prpl
test `Physical Units and Native Decimal Equations` {
    let dist = 100.0<m>
    let elapsed = 10.0<s>
    let speed = dist / elapsed
    let exact = 0.10d + 0.20d
    let invoice = (19.99d * 3) * (1 + 0.08d)
    let quad = 1.5d + 2.5d ^ 2
    assert(speed == 10.0<m/s>, `meters divided by seconds equals m/s`)
    assert(exact == 0.3d && invoice == 64.7676d && quad == 7.75d, `exact base-10 math`)
    print(`speed={speed} exact={exact} invoice={invoice} quad={quad}`)
}
```

Output:

```text
speed=10.0 m/s exact=0.30 invoice=64.7676 quad=7.75
```

Verified test: `Physical Units and Native Decimal Equations` (`7c511cbe9370`).
