# Limits on values

A type can set limits, like `int(0, 150)`. Data that breaks a limit gives an error.
The error message is yours.

## Recipe

```prpl
test "limits on values" {
    let ok = "\{\"name\": \"Tea\", \"cents\": 250, \"count\": 2}" as Item or exit "bad"
    print(money(line_total(ok)))
    let bad = "\{\"name\": \"\", \"cents\": 250, \"count\": 2}" as Item
    if bad is ValidationError {
        print(bad.message)
    }
}
```

## Output

```console
5.00
A name has 1 to 40 letters
```

---

Verified by the test `limits on values` in `05_errors_test.prpl` (line 47). It passes in the tree and slab backends. Fingerprint: `9011ca683907`.

Back: [Say what went wrong](../05-errors/02-own-errors.md) · Next: [Make a function](../06-functions/01-fn.md)
