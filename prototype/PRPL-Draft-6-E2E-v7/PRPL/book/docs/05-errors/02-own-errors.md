# Say what went wrong

A function can return a value or an error. Write the two types with `or` between them.
The caller uses `is` to see which one came back.

## Recipe

```prpl
test "say what went wrong" {
    for word in ["7", "seven", "-3"] {
        let r = parse_count(word)
        if r is CountError.NotANumber(w) {
            print("{w} is not a number")
        } else if r is CountError.BelowZero(n) {
            print("{n} is below zero")
        } else {
            print("count is {r}")
        }
    }
}
```

## Helpers

The recipe uses these declarations from the same file.

```prpl
enum CountError {
    NotANumber(text)
    BelowZero(int)
}

fn parse_count(word: text): int or CountError {
    let n = word as int or return CountError.NotANumber(word)
    if n < 0 {
        return CountError.BelowZero(n)
    }
    return n
}
```

## Output

```console
count is 7
seven is not a number
-3 is below zero
```

---

Verified by the test `say what went wrong` in `05_errors_test.prpl` (line 17). It passes in the tree and slab backends. Fingerprint: `68eba6d384c2`.

Back: [Use a backup value](../05-errors/01-backup.md) · Next: [Limits on values](../05-errors/03-limits.md)
