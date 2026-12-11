# Replace the network with a mock

`testing.mock(url, body)` gives a fixed answer to `http.get` in this test only.
So this stays a unit test. A unit test that reaches the real network fails.

## Recipe

```prpl
test "convert to dollars with a price feed" {
    testing.mock("https://prices.test/usd", "1.10")
    let usd = in_usd(1_000, "https://prices.test/usd") or exit "no exchange rate"
    print(usd)
    assert(usd == 1_100)
    testing.mock_down("https://prices.test/down")
    let failed = in_usd(1_000, "https://prices.test/down")
    assert(failed is ShopError)
}
```

## Output

```console
1100
```

---

Verified by the test `convert to dollars with a price feed` in `07_shop_test.prpl` (line 79). It passes in the tree and slab backends. Fingerprint: `e47f410e2735`.

Back: [Check a whole text with a snapshot](../07-shop/05-snapshots.md) · Next: [An integration test with real files](../07-shop/07-integration.md)
