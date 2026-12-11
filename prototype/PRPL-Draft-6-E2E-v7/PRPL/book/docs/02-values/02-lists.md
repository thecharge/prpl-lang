# Lists

A list holds values in order. The first value has index 0.
`len` counts the values. A slice like `[1:3]` takes a part.

## Recipe

```prpl
test "lists" {
    let colors = ["red", "green", "blue", "gray"]
    print(len(colors))
    print(colors[0])
    print(colors[1:3])
    assert(colors[3] == "gray")
}
```

## Output

```console
4
red
["green", "blue"]
```

---

Verified by the test `lists` in `02_values_test.prpl` (line 19). It passes in the tree and slab backends. Fingerprint: `5132867e97ae`.

Back: [Whole numbers and decimals](../02-values/01-numbers.md) · Next: [Records](../02-values/03-records.md)
