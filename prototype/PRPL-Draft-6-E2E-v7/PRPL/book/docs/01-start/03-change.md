# Change a value

Add `mut` when a value must change. `+=` adds to the value.
Without `mut`, the change is an error.

## Recipe

```prpl
test "change a value" {
    let mut count = 0
    count += 1
    count += 1
    print("count is {count}")
    assert(count == 2)
}
```

## Output

```console
count is 2
```

---

Verified by the test `change a value` in `01_start_test.prpl` (line 24). It passes in the tree and slab backends. Fingerprint: `14ccdcf61cf1`.

Back: [Give a value a name](../01-start/02-names.md) · Next: [Whole numbers and decimals](../02-values/01-numbers.md)
