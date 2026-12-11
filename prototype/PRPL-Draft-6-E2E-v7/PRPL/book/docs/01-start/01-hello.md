# Say hello

A program is a list of lines. PRPL runs them from top to bottom.
`print` shows text on the screen.

## Recipe

```prpl
test "say hello" {
    print("Hello, world")
}
```

## Output

```console
Hello, world
```

---

Verified by the test `say hello` in `01_start_test.prpl` (line 5). It passes in the tree and slab backends. Fingerprint: `6a75bab49c77`.

Next: [Give a value a name](../01-start/02-names.md)
