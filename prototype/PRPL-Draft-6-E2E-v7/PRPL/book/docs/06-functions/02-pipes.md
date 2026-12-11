# Small functions and pipes

`x => x * 2` is a small function with no name.
`|>` passes a value to the next step. Read it as "then".

## Recipe

```prpl
test "small functions and pipes" {
    let big = [3, 8, 1, 9]
        |> filter(n => n > 2)
        |> map(n => n * 10)
        |> collect()
    print(big)
    assert(len(big) == 3)
}
```

## Output

```console
[30, 80, 90]
```

---

Verified by the test `small functions and pipes` in `06_functions_test.prpl` (line 17). It passes in the tree and slab backends. Fingerprint: `b999db905076`.

Back: [Make a function](../06-functions/01-fn.md) · Next: [Values on demand](../06-functions/03-generators.md)
