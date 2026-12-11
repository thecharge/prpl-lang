# Count

`0..3` means 0, 1, and 2. The last number is not part of it.

## Recipe

```prpl
test "count" {
    let mut total = 0
    for i in 0..3 {
        print(i)
        total += i
    }
    assert(total == 3)
}
```

## Output

```console
0
1
2
```

---

Verified by the test `count` in `04_loops_test.prpl` (line 13). It passes in the tree and slab backends. Fingerprint: `6e3c4198b01d`.

Back: [Do something for each value](../04-loops/01-each.md) · Next: [Repeat while a test is true](../04-loops/03-while.md)
