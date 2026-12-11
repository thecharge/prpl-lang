# Skip a value or stop the loop

`skip` goes to the next value. `stop` ends the loop.

## Recipe

```prpl
test "skip a value or stop the loop" {
    for n in 1..10 {
        if n % 2 == 0 {
            skip
        }
        if n > 6 {
            stop
        }
        print(n)
    }
}
```

## Output

```console
1
3
5
```

---

Verified by the test `skip a value or stop the loop` in `04_loops_test.prpl` (line 38). It passes in the tree and slab backends. Fingerprint: `38466d8dc09b`.

Back: [Repeat while a test is true](../04-loops/03-while.md) · Next: [Make a list with a loop](../04-loops/05-collect.md)
