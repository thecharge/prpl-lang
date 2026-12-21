# Chapter 8: Structured Concurrency with `cap`
Run parallel work safely using `for item in items cap N`.
`cap 1` runs on one thread. `cap 4` runs up to 4 workers. `cap 0` scales to available CPU cores.
Results always return in deterministic input order.

```prpl
fn square(n: int): int {
    return n * n
}

test "Bounded Parallel Loops with cap" {
    let inputs = [2, 3, 4, 5]
    let squares = for x in inputs cap 2 {
        yield square(x)
    }
    assert(squares == [4, 9, 16, 25], "deterministic parallel cap loop")
    print("squares={squares}")
}
```

Output:

```text
squares=[4, 9, 16, 25]
```

Verified test: `Bounded Parallel Loops with cap` (`eff2d8ac3238`).
