# Show money as text

`money` writes cents as a price with two digits after the point.
The cases 10 and 123456 were added after `prpl mutate` found gaps.

## Recipe

```prpl
test "money({c.cents}) is {c.want}" for c in money_cases() {
    assert(money(c.cents) == c.want)
}
```

## Cases

Each case is its own test. All 5 pass.

- `money(5) is 0.05`
- `money(10) is 0.10`
- `money(50) is 0.50`
- `money(1234) is 12.34`
- `money(123456) is 1234.56`

## Output

```console
── money(5) is 0.05
── money(10) is 0.10
── money(50) is 0.50
── money(1234) is 12.34
── money(123456) is 1234.56
```

---

Verified by the test `money({c.cents}) is {c.want}` in `07_shop_test.prpl` (line 51). It passes in the tree and slab backends. Fingerprint: `545c2962b849`.

Back: [A rule that holds for every value](../07-shop/03-any.md) · Next: [Check a whole text with a snapshot](../07-shop/05-snapshots.md)
