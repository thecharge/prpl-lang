# Run rounds at the same time

`cap 3` lets up to three rounds of the loop run at once.
The list keeps the order of the rounds, even when some finish early.

## Recipe

```prpl
test "run rounds at the same time" {
    let squares = for i in 0..6 cap 3 {
        sleep(60 - i * 10)
        yield i * i
    }
    print(squares)
    assert(squares == [0, 1, 4, 9, 16, 25])
}
```

## Output

```console
[0, 1, 4, 9, 16, 25]
```

---

Verified by the test `run rounds at the same time` in `08_together_test.prpl` (line 8). It passes in the tree and slab backends. Fingerprint: `2f9fa8565251`.

Back: [An end-to-end test runs the program](../07-shop/08-e2e.md) · Next: [Give a task a memory limit](../08-together/02-memory-limits.md)
