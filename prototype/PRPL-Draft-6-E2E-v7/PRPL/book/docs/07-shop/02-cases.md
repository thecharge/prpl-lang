# One recipe, many cases

`test "..." for c in cases` runs the body once per case. Each case is its own test, with its own name.
One failing case does not hide the others. The name of each case comes from its fields.

## Recipe

```prpl
test "apply {c.label}" for c in discount_cases() {
    let got = apply(c.total, c.discount)
    print("{money(c.total)} with {c.label} is {money(got)}")
    assert(got == c.want)
}
```

## Cases

Each case is its own test. All 6 pass.

- `apply nothing`
- `apply 25 percent`
- `apply 3.00 off`
- `apply 10.00 off`
- `apply 5.00 off a small total`
- `apply 0 percent`

## Output

```console
── apply nothing
10.00 with nothing is 10.00
── apply 25 percent
10.00 with 25 percent is 7.50
── apply 3.00 off
10.00 with 3.00 off is 7.00
── apply 10.00 off
10.00 with 10.00 off is 0.00
── apply 5.00 off a small total
2.00 with 5.00 off a small total is 0.00
── apply 0 percent
2.05 with 0 percent is 2.05
```

---

Verified by the test `apply {c.label}` in `07_shop_test.prpl` (line 17). It passes in the tree and slab backends. Fingerprint: `1d520989e2aa`.

Back: [Build test data with a factory](../07-shop/01-factories.md) · Next: [A rule that holds for every value](../07-shop/03-any.md)
