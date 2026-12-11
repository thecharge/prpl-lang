# Keep the last values in a ring

A ring queue has a fixed number of slots. When it is full, a new value takes the place of the oldest one.
Each slot is paid for once. A loop that pushes a million values uses the same memory as one that pushes three.
A ring holds values of one fixed size: numbers, bool, or records of them.

## Recipe

```prpl
test "keep the last values in a ring" {
    let recent: Ring<Reading> = queue.ring(3)
    for i in 0..10 {
        queue.push(recent, { minute: i, celsius: 20.0 + float(i) })
    }
    let last = queue.items(recent) |> map(r => r.minute) |> collect()
    print(last)
    assert(last == [7, 8, 9])
    let fits = mem.limit(2_000, () => count_in_ring(100_000)) or -1
    print(fits)
    assert(fits == 3)
}
```

## Helpers

The recipe uses these declarations from the same file.

```prpl
type Reading = { minute: int, celsius: float }

fn count_in_ring(n: int): int {
    let r: Ring<Reading> = queue.ring(3)
    for i in 0..n {
        queue.push(r, { minute: i, celsius: 0.0 })
    }
    return queue.len(r)
}
```

## Output

```console
[7, 8, 9]
3
```

---

Verified by the test `keep the last values in a ring` in `08_together_test.prpl` (line 44). It passes in the tree and slab backends. Fingerprint: `9aac8c16c272`.

Back: [Give a task a memory limit](../08-together/02-memory-limits.md) · Next: [How this book is made](../09-testing/01-pages.md)
