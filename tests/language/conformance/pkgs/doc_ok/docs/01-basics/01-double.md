# Double a number

`double` gives two times its input.

## Recipe

```prpl
test `double a number` {
    print(double(sample()))
    assert(double(4) == 8)
}
```

## Helpers

The recipe uses these declarations from the same file.

```prpl
fn sample(): int {
    return 21
}
```

## Output

```console
42
```

---

Verified by the test `double a number` in `book_test.prpl` (line 9). It passes in the tree and slab backends. Fingerprint: `c29f64f59f73`.
