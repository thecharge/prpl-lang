# Records

A record groups named values. Use a dot to read one value.
Braces on the left side take values out by name.

## Recipe

```prpl
test "records" {
    let ana = { name: "Ana", age: 31 }
    print(ana.name)
    let { name, age } = ana
    print("{name}, {age}")
    assert(age == 31)
}
```

## Output

```console
Ana
Ana, 31
```

---

Verified by the test `records` in `02_values_test.prpl` (line 31). It passes in the tree and slab backends. Fingerprint: `27db20fff149`.

Back: [Lists](../02-values/02-lists.md) · Next: [Copy with changes](../02-values/04-spread.md)
