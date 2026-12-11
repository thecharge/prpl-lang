# Chapter 6: Explicit Error Handling and Control Flow
PRPL has no hidden exceptions or silent null crashes.
Handle fallible expressions right at the call site with `or`.

## Supported `or` Handlers
| Form | Effect on Failure |
| --- | --- |
| `expr or fallback` | Use the fallback default value |
| `expr or return err` | Return early from the current function |
| `expr or exit "msg"` | Print message to stderr and exit 1 |
| `expr or skip` | Skip to the next loop iteration |
| `expr or stop` | Break out of the current loop |

## Deterministic Loops
Loops run in strict deterministic order on both the VM and compiled native binaries.

```prpl
test "Explicit Error Handling and Loops" {
    let ok_val = safe_delta(50, 8)
    let fallback = safe_delta(50, 0)
    assert(ok_val == 42, "valid input returns 42")
    assert(fallback == 0, "invalid bound returns safe fallback")

    let mut total = 0
    for n in 2..6 {
        total += square(n)
    }
    assert(total == 54, "sum of squares 2..5 is 54")
    print("ok={ok_val} fallback={fallback} total={total}")
}
```

Output:

```text
ok=42 fallback=0 total=54
```

Verified test: `Explicit Error Handling and Loops` (`f7055240a943`).
