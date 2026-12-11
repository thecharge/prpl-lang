# Chapter 4: Structured Parallel Loops
Add `cap N` to run independent loop work in parallel.
Results always return in deterministic input order.

```prpl
test "Parallel Loops with cap" {
    let inputs = [2, 3, 4, 5]
    let outputs = for x in inputs cap 2 {
        yield square(x)
    }
    assert(len(outputs) == 4, "four squared outputs")
    print("squares = {outputs}")
}
```

Output:

```text
squares = [4, 9, 16, 25]
```

Verified test: `Parallel Loops with cap` (`424043d62134`).
