# Wrap a function

A decorator wraps a function in another function.
Mark it with `@decorator`. Then put `@name` above any function.

## Recipe

```prpl
test "wrap a function" {
    print(five())
    assert(five() == 10)
}
```

## Helpers

The recipe uses these declarations from the same file.

```prpl
@decorator
fn twice(f: fn(): int): fn(): int {
    return () => f() + f()
}

@twice
@idempotent
fn five(): int {
    return 5
}
```

## Output

```console
10
```

---

Verified by the test `wrap a function` in `06_functions_test.prpl` (line 47). It passes in the tree and slab backends. Fingerprint: `a988549ff6b1`.

Back: [Values on demand](../06-functions/03-generators.md) · Next: [Build test data with a factory](../07-shop/01-factories.md)
