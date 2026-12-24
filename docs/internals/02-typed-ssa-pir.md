# Follow a value through optimization
PRPL lowers checked expressions into an intermediate representation called PIR.
The optimizer can replace a constant expression with its result.
A replacement must preserve faults and the order of effects.

Here the shift selects bit three. The second assertion compares it with a precomputed mask.
The test checks the result. Inspect the optimizer report to see which expressions it folded.

```prpl
test `Compare computed and constant masks` {
    let mask = 1 << 3
    assert(mask == 8)
    assert((13 & mask) == (13 & 8))
    print(`mask={mask}`)
}
```

Output:

```text
mask=8
```

Verified test: `Compare computed and constant masks` (`7bd91d90bceb`).
