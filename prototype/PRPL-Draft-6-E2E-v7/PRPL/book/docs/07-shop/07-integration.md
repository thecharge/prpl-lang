# An integration test with real files

`@integration` marks a test that uses real files or services. `testing.tempdir()` gives a new empty folder.
The folder is deleted when the test ends.

## Recipe

```prpl
@integration
test "load a cart from a file" {
    let dir = testing.tempdir()
    write("{dir}/cart.json", "[\{\"name\": \"Tea\", \"cents\": 250, \"count\": 2}]") or exit "cannot write"
    let cart = load_cart("{dir}/cart.json") or exit "cannot load"
    print(money(cart_total(cart)))
    assert(len(cart) == 1)
    let missing = load_cart("{dir}/nothing.json")
    assert(missing is ShopError)
}
```

## Output

```console
5.00
```

---

Verified by the test `load a cart from a file` in `07_shop_test.prpl` (line 94). It passes in the tree and slab backends. Fingerprint: `1a470ec95c22`.

Back: [Replace the network with a mock](../07-shop/06-mocks.md) · Next: [An end-to-end test runs the program](../07-shop/08-e2e.md)
