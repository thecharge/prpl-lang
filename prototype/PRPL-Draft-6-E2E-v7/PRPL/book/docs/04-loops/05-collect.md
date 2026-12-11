# Make a list with a loop

A loop can give a list. Each `yield` adds one value to it.

## Recipe

```prpl
test "make a list with a loop" {
    let squares = for n in 1..5 {
        yield n * n
    }
    print(squares)
    assert(len(squares) == 4)
}
```

## Output

```console
[1, 4, 9, 16]
```

---

Verified by the test `make a list with a loop` in `04_loops_test.prpl` (line 53). It passes in the tree and slab backends. Fingerprint: `bc5b7166bf60`.

Back: [Skip a value or stop the loop](../04-loops/04-skip-stop.md) · Next: [Use a backup value](../05-errors/01-backup.md)
