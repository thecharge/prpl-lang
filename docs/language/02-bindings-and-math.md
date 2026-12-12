# Chapter 2: Bindings, Functions, and Checked Math
PRPL uses `let` for immutable bindings by default.
There is no `const` keyword because `let` values never change unless you add `mut`.
Every statement ends with a newline and never uses semicolons.

## Checked Arithmetic
Whole-number math checks overflow on every step and traps `F002` instead of wrapping silently.
Use `div(a, b)` for integer division because `/` always performs floating-point division.

## Function Declarations
Declare parameter types and return types with a colon, as in `fn add(a: int, b: int): int`.

```prpl
test "Bindings, Functions, and Checked Math" {
    let base = 10
    let mut acc = base
    for step in 1..=4 {
        acc += step
    }
    let half = div(acc, 2)
    assert(acc == 20 && half == 10, "checked integer math and div")
    print("acc={acc} half={half}")
}
```

Output:

```text
acc=20 half=10
```

Verified test: `Bindings, Functions, and Checked Math` (`fb5d735de086`).
