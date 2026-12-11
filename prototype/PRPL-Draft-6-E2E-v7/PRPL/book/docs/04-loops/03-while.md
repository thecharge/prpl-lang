# Repeat while a test is true

Put a test after `for` to repeat while it is true.
Plain `for` with no test repeats until `stop`.

## Recipe

```prpl
test "repeat while a test is true" {
    let mut n = 1
    for n < 100 {
        n = n * 3
    }
    print(n)
    assert(n == 243)
}
```

## Output

```console
243
```

---

Verified by the test `repeat while a test is true` in `04_loops_test.prpl` (line 26). It passes in the tree and slab backends. Fingerprint: `55d52007eeb8`.

Back: [Count](../04-loops/02-count.md) · Next: [Skip a value or stop the loop](../04-loops/04-skip-stop.md)
