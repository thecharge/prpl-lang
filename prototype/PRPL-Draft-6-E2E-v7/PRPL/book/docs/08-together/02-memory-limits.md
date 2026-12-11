# Give a task a memory limit

`mem.limit(bytes, f)` runs `f` inside a memory boundary. It gives the value of `f`, or `MemoryError.Full`.
When memory runs out, the boundary frees its memory at once. Then the program goes on.
In zero-storage mode, every loop with `cap` must run inside such a boundary.

## Recipe

```prpl
test "give a task a memory limit" {
    let fits = mem.limit(10_000, () => len(numbers(10))) or -1
    print(fits)
    let too_big = mem.limit(1_000, () => len(numbers(500)))
    if too_big is MemoryError.Full(needed, limit) {
        print("needed {needed} more bytes, but the limit is {limit}")
    }
    assert(fits == 10)
}
```

## Helpers

The recipe uses these declarations from the same file.

```prpl
fn numbers(n: int): int[] {
    let xs = for i in 0..n {
        yield i
    }
    return xs
}
```

## Output

```console
10
needed 4016 more bytes, but the limit is 1000
```

---

Verified by the test `give a task a memory limit` in `08_together_test.prpl` (line 22). It passes in the tree and slab backends. Fingerprint: `fd2007344e0e`.

Back: [Run rounds at the same time](../08-together/01-cap.md) · Next: [Keep the last values in a ring](../08-together/03-ring-queue.md)
