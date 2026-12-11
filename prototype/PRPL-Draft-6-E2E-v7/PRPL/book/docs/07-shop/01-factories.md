# Build test data with a factory

A factory makes valid test data. `{ ...any(), name: "Tea" }` makes a random valid Item, then sets the name.
The test fixes only the fields it checks. It runs 100 times with other random values.

## Recipe

```prpl
test "build test data with a factory" {
    let tea: Item = { ...any(), name: "Tea", cents: 250, count: 2 }
    let cake: Item = { ...any(), cents: 400, count: 1 }
    assert(cart_total([tea, cake]) == 900)
}
```

## Output

This recipe prints nothing. Its checks pass.

---

Verified by the test `build test data with a factory` in `07_shop_test.prpl` (line 7). It passes in the tree and slab backends. Fingerprint: `3a74ff1997f7`.

Back: [Wrap a function](../06-functions/04-decorators.md) · Next: [One recipe, many cases](../07-shop/02-cases.md)
