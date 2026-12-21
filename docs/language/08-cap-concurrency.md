# Chapter 8: Structured Concurrency (`cap`), Distributed `@stage`, GPU, and Embedded
Run bounded parallel work with `for item in items cap N`.
`cap 1` runs on one thread. `cap 4` runs up to 4 workers. `cap auto` matches CPU cores.
Results always return in deterministic input order.

## Beyond One Machine: `@stage`, `@gpu`, and Embedded
- Mark resumable distributed stages with `@stage` and configure peers in `cluster.toml`.
- Mark pure numeric kernels with `@gpu` for SPIR-V / PTX compilation.
- Target MCUs with `--profile embedded` and board TOML pin definitions.

<!-- ANIM:execution-topology -->

## Step-by-Step: Bounded Parallel Map
1. Write a pure function for one work item.
2. Loop with `cap 2` and `yield` each result.
3. Check that output preserves exact input order.

```prpl
fn square(n: int): int {
    return n * n
}

test `Bounded Parallel Loops with cap` {
    let inputs = [2, 3, 4, 5]
    let squares = for x in inputs cap 2 {
        yield square(x)
    }
    assert(squares == [4, 9, 16, 25], `deterministic parallel cap loop`)
    print(`squares={squares}`)
}
```

Output:

```text
squares=[4, 9, 16, 25]
```

Verified test: `Bounded Parallel Loops with cap` (`a46b4f726dbe`).
