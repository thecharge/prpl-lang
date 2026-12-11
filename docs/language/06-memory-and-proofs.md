# Chapter 6: Zero-GC Memory and Proofs
PRPL frees scoped regions in O(1) time without garbage collection.
Pure helper functions support static SMT verification with `prpl prove`.

```prpl
test "Zero-GC Memory and Proofs" {
    let a = clamp_zero(-12)
    let b = clamp_zero(9)
    assert(a == 0, "negative clamps to zero")
    assert(b == 9, "positive stays unchanged")
    print("clamped: {a}, {b}")
}
```

Output:

```text
clamped: 0, 9
```

Verified test: `Zero-GC Memory and Proofs` (`aee3a84f5ed0`).
