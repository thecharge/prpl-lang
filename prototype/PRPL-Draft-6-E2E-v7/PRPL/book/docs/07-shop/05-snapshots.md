# Check a whole text with a snapshot

`testing.snapshot(value)` saves the value the first time. Later runs compare it and show a diff.
`prpl test --update` saves a new snapshot when a change is right. `--ci` fails when one is missing.

## Recipe

```prpl
test "the receipt layout" {
    let text = receipt(demo_cart(), Discount.Percent(10))
    print(text)
    testing.snapshot(text)
}
```

## Output

```console
Tea x2 5.00
Cake x1 4.00
total 8.10
```

---

Verified by the test `the receipt layout` in `07_shop_test.prpl` (line 69). It passes in the tree and slab backends. Fingerprint: `cce6b8b2751c`.

Back: [Show money as text](../07-shop/04-money.md) · Next: [Replace the network with a mock](../07-shop/06-mocks.md)
