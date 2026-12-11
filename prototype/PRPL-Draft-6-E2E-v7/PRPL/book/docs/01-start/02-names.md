# Give a value a name

`let` gives a value a name. Put the name in braces to use it inside text.
A name made with `let` never changes.

## Recipe

```prpl
test "give a value a name" {
    let name = "Ana"
    let age = 31
    print("{name} is {age} years old")
    assert(age == 31)
}
```

## Output

```console
Ana is 31 years old
```

---

Verified by the test `give a value a name` in `01_start_test.prpl` (line 13). It passes in the tree and slab backends. Fingerprint: `b12d13b74150`.

Back: [Say hello](../01-start/01-hello.md) · Next: [Change a value](../01-start/03-change.md)
