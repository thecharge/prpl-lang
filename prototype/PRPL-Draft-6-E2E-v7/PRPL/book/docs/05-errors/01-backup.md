# Use a backup value

`as` turns text into a number. It can fail.
`or` gives the value to use when it fails.

## Recipe

```prpl
test "use a backup value" {
    let good = "42" as int or 0
    let bad = "forty" as int or 0
    print(good)
    print(bad)
    assert(bad == 0)
}
```

## Output

```console
42
0
```

---

Verified by the test `use a backup value` in `05_errors_test.prpl` (line 5). It passes in the tree and slab backends. Fingerprint: `c444cd6a2cb4`.

Back: [Make a list with a loop](../04-loops/05-collect.md) · Next: [Say what went wrong](../05-errors/02-own-errors.md)
