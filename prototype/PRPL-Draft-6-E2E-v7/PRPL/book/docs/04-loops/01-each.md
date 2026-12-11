# Do something for each value

`for` is the only loop. This form runs once for each value in a list.

## Recipe

```prpl
test "do something for each value" {
    for fruit in ["apple", "pear"] {
        print("I like {fruit}")
    }
}
```

## Output

```console
I like apple
I like pear
```

---

Verified by the test `do something for each value` in `04_loops_test.prpl` (line 4). It passes in the tree and slab backends. Fingerprint: `d30111a25a7f`.

Back: [Ask what a value is](../03-choices/02-is.md) · Next: [Count](../04-loops/02-count.md)
