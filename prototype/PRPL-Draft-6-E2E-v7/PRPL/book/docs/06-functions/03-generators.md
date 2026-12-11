# Values on demand

A function with `yield` makes values one at a time.
`take` asks for only as many as it needs. So the list can be endless.

## Recipe

```prpl
test "values on demand" {
    let first = naturals() |> take(4) |> collect()
    print(first)
}
```

## Helpers

The recipe uses these declarations from the same file.

```prpl
fn naturals(): yield int {
    let mut n = 0
    for {
        yield n
        n += 1
    }
}
```

## Output

```console
[0, 1, 2, 3]
```

---

Verified by the test `values on demand` in `06_functions_test.prpl` (line 30). It passes in the tree and slab backends. Fingerprint: `026f1e83b9c0`.

Back: [Small functions and pipes](../06-functions/02-pipes.md) · Next: [Wrap a function](../06-functions/04-decorators.md)
