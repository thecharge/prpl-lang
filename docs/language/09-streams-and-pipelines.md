# Chapter 9: Lazy Streams, Pipelines (`|>`), and File I/O
A function returning `: yield T` is a lazy generator that produces one item at a time.
Chain generators with `|>` (`filter`, `map`, `take`) so memory stays O(1) while streaming.

## File I/O and Capabilities
Read files with `read(path)` and write files with `write(path, content)` (`std/fs`).
Declare `fs = "read"` or `fs = "write"` under `[capabilities]` in `pkg.toml`.
Use `fs.safe_path(root, rel)` to block `../` path traversal automatically.

```prpl
fn even_numbers(limit: int): yield int {
    for i in 0..limit {
        if i % 2 == 0 {
            yield i
        }
    }
}

test "Lazy Generators and Pull-Based Pipelines" {
    let top_three = even_numbers(20)
        |> filter(x => x > 4)
        |> map(x => x * 10)
        |> take(3)
        |> collect()
    assert(top_three == [60, 80, 100], "lazy generator pipeline")
    print("top_three={top_three}")
}
```

Output:

```text
top_three=[60, 80, 100]
```

Verified test: `Lazy Generators and Pull-Based Pipelines` (`d5913b9d328a`).
