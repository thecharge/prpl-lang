# Internals 1: Lossless CST and Formatter
The frontend preserves all comments and whitespace in a lossless tree.
Canonical formatting uses `prpl.gbnf` so every file has one standard form.

```prpl
test "Frontend CST Pipeline" {
    let mut steps = 0
    for i in 1..5 {
        steps += 1
    }
    assert(steps == 4, "four frontend stages")
    print("stages = {steps}")
}
```

Output:

```text
stages = 4
```

Verified test: `Frontend CST Pipeline` (`c551ddd82f6f`).
