# A rule that holds for every value

`any()` picks random values inside the limits. The test runs 100 times.
Here the rule is: a discount never gives a total below zero.

## Recipe

```prpl
test "a rule that holds for every value" {
    let total: int(0, 100_000) = any()
    let off: int(0, 200_000) = any()
    let pct: int(0, 100) = any()
    assert(apply(total, Discount.Off(off)) >= 0)
    assert(apply(total, Discount.Percent(pct)) >= 0)
    assert(apply(total, Discount.Percent(pct)) <= total)
}
```

## Output

This recipe prints nothing. Its checks pass.

---

Verified by the test `a rule that holds for every value` in `07_shop_test.prpl` (line 38). It passes in the tree and slab backends. Fingerprint: `dcfd8b5f4b92`.

Back: [One recipe, many cases](../07-shop/02-cases.md) · Next: [Show money as text](../07-shop/04-money.md)
