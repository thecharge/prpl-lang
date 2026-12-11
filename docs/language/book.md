# PRPL Language Book

# Chapter 1: Basics and Functions
Values are immutable by default.
Add `mut` when a variable needs to change.
Every whole-number operation checks for overflow.

```prpl
test "Basics and Functions" {
    let mut sum = 0
    for i in 1..6 {
        sum += square(i)
    }
    assert(sum == 55, "sum of squares 1..5 is 55")
    print("sum = {sum}")
}
```

Output:

```text
sum = 55
```

Verified test: `Basics and Functions` (`e833841f6959`).

# Chapter 2: Types and Data Validation
Record types define exact bounds and default values.
The `as` operator validates outside CSV data in one pass.

```prpl
test "Types and Validation" {
    let people = read("../prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/data/people.csv") as Person[] or exit "missing people.csv"
    let mut adults = 0
    for p in people {
        if p.age >= 18 {
            adults += 1
            print("{p.name} ({p.city}) is {p.age}")
        }
    }
    assert(adults == 2, "two adults in sample")
    print("adults = {adults} / {len(people)}")
}
```

Output:

```text
Ada (London) is 36
Chen (Taipei) is 41
adults = 2 / 4
```

Verified test: `Types and Validation` (`140ccce8b630`).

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

# Chapter 5: Filtering Verified Records
Loops filter typed records without manual memory management.
Scoped buffers free automatically on exit.

```prpl
test "Filtering Verified Records" {
    let people = read("../prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/data/people.csv") as Person[] or exit "missing people.csv"
    let mut min_age = 999
    for p in people {
        if p.age < min_age {
            min_age = p.age
        }
    }
    assert(min_age == 12, "youngest age is 12")
    print("youngest = {min_age}")
}
```

Output:

```text
youngest = 12
```

Verified test: `Filtering Verified Records` (`36454f2f3f3d`).

# Chapter 6: Zero-GC Memory and Proofs
PRPL frees scoped regions in O(1) time without garbage collection.
Pure helper functions support static SMT verification with `prpl prove`.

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

