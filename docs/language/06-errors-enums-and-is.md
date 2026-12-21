# Chapter 6: Explicit Errors, Enums, and Pattern Checks
PRPL has no hidden exceptions and no silent null pointer crashes.
Handle fallible values directly at the call site using `or`.

| Form | Effect on Failure |
| :--- | :--- |
| `expr or fallback` | Substitute a safe default value |
| `expr or return err` | Propagate the failure to the caller |
| `expr or exit "msg"` | Print a clean error and exit with code 1 |
| `expr or skip` / `stop` | Continue or break out of the enclosing loop |

## Level 1 `enum` and `is`
Model fixed states with `enum` and unpack variants safely with `if value is Enum.Variant(x)`.

```prpl
fn safe_delta(a: int, b: int): int {
    if b <= 0 {
        return 0
    }
    return a - b
}

enum ParseOutcome {
    Ready(int)
    Missing(text)
}

test `Explicit Error Handling, Enums, and Pattern Checks` {
    let ok_val = safe_delta(50, 8)
    let fallback = safe_delta(50, 0)
    let outcome = ParseOutcome.Ready(ok_val)
    let mut extracted = 0
    if outcome is ParseOutcome.Ready(v) {
        extracted = v
    }
    assert(extracted == 42 && fallback == 0, `enum matching and safe fallback`)
    print(`extracted={extracted} fallback={fallback}`)
}
```

Output:

```text
extracted=42 fallback=0
```

Verified test: `Explicit Error Handling, Enums, and Pattern Checks` (`f39eb3b90300`).
