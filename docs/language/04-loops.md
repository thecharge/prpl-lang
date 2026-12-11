# Chapter 4: Loops and Deterministic Order
Loops accumulate values in strict deterministic order.
Native C11 and the reference VM produce identical output.

```prpl
test "Deterministic Loops" {
    let mut total = 0
    let mut count = 0
    for n in 2..6 {
        total += square(n)
        count += 1
    }
    assert(count == 4, "four loop iterations")
    assert(total == 54, "sum of squares 2..5 is 54")
    print("count={count} total={total}")
}
```

Output:

```text
count=4 total=54
```

Verified test: `Deterministic Loops` (`f37b21fc61e6`).
