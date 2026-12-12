# Chapter 9: Lazy Streams and Pipelines
Functions with `: yield T` compile into stackless state machines that produce one item at a time.
Chain streams with `|>` to filter, map, and take values in constant memory.
This same streaming architecture lets PRPL search a 1.00 GiB JSON file under a 14 MB ceiling.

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
