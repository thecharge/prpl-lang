# Whole numbers and decimals

An `int` is a whole number. A `float` has a decimal point.
Use `div` to divide whole numbers. `/` is for decimals only.

## Recipe

```prpl
test "whole numbers and decimals" {
    let apples = 7
    let people = 2
    print(div(apples, people))
    print(apples % people)
    print(7.0 / 2.0)
    print(2.0 ^ 3)
    assert(div(apples, people) == 3)
}
```

## Output

```console
3
1
3.5
8.0
```

---

Verified by the test `whole numbers and decimals` in `02_values_test.prpl` (line 5). It passes in the tree and slab backends. Fingerprint: `501a41960cc9`.

Back: [Change a value](../01-start/03-change.md) · Next: [Lists](../02-values/02-lists.md)
