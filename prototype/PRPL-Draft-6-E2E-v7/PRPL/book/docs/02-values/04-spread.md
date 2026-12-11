# Copy with changes

Three dots copy every value into a new record or list.
Then you can change some values. The old record stays the same.

## Recipe

```prpl
test "copy with changes" {
    let ana = { name: "Ana", age: 31 }
    let older = { ...ana, age: ana.age + 1 }
    let more = [...[1, 2], 3]
    print(older)
    print(ana)
    print(more)
    assert(ana.age == 31)
}
```

## Output

```console
{ name: "Ana", age: 32 }
{ name: "Ana", age: 31 }
[1, 2, 3]
```

---

Verified by the test `copy with changes` in `02_values_test.prpl` (line 43). It passes in the tree and slab backends. Fingerprint: `46196622c8c4`.

Back: [Records](../02-values/03-records.md) · Next: [Choose with if](../03-choices/01-if.md)
