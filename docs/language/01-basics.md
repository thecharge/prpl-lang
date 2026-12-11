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
