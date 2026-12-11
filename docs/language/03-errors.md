# Chapter 3: Explicit Error Handling
PRPL replaces hidden exceptions with explicit checks and fallbacks.
Guard boundary inputs cleanly before computing results.

```prpl
test "Explicit Error Handling" {
    let ok_val = safe_delta(50, 8)
    let fallback = safe_delta(50, 0)
    assert(ok_val == 42, "valid input returns 42")
    assert(fallback == 0, "invalid bound returns safe fallback")
    print("ok={ok_val} fallback={fallback}")
}
```

Output:

```text
ok=42 fallback=0
```

Verified test: `Explicit Error Handling` (`9ab11df21f00`).
