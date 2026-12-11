# Chapter 7: Zero-GC Memory, Concurrency, and Proofs
PRPL frees scoped regions in O(1) time with no garbage collector pauses.
Structured `cap` loops prevent data races statically at compile time.
Pure functions support automated SMT verification with `prove` blocks.

## Scoped Region Lifecycle
```mermaid
stateDiagram-v2
    [*] --> ScopeEnter: Enter block or mem.limit
    ScopeEnter --> Allocate: Bump-allocate in 64 KiB page
    Allocate --> Adopt: Return or yield promotes result
    Allocate --> ScopeExit: Normal exit, error, or defer unwind
    Adopt --> ScopeExit
    ScopeExit --> [*]: O(1) page reset
```

```prpl
test "Zero-GC Memory and Proofs" {
    let a = clamp_zero(-12)
    let b = clamp_zero(9)
    assert(a == 0, "negative clamps to zero")
    assert(b == 9, "positive stays unchanged")
    print("clamped: {a}, {b}")
}
```

Output:

```text
clamped: 0, 9
```

Verified test: `Zero-GC Memory and Proofs` (`aee3a84f5ed0`).
