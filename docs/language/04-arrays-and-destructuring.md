# Chapter 4: Arrays, Slicing, and Destructuring
Lists combine Python-style negative indexing with TypeScript-style destructuring.

## Indexing and Slicing Forms
| Syntax | Meaning | Example on `[10, 20, 30, 40, 50]` |
| --- | --- | --- |
| `arr[1]` | Single element (0-based) | `20` |
| `arr[-1]` | Negative index from end | `50` |
| `arr[1:3]` | Half-open colon slice | `[20, 30]` |
| `arr[0..3]` | Half-open range slice | `[10, 20, 30]` |
| `arr[1...2]` | Inclusive range slice | `[20, 30]` |
| `arr[-2:]` | Last two elements | `[40, 50]` |
| `arr[:-1]` | All except the last element | `[10, 20, 30, 40]` |

## Nested Record and Array Destructuring
Destructure flat records, renamed nested fields, arrays with `...rest`, and mixed structures.
Use `_` to skip unwanted elements cleanly.
Rest patterns work at the start, middle, or end of a list pattern.

```prpl
test "Arrays, Slicing, and Nested Destructuring" {
    let arr = [10, 20, 30, 40, 50]
    assert(arr[1] == 20 && arr[-1] == 50, "positive and negative indexing")
    assert(arr[1...2] == [20, 30], "inclusive range slice")
    assert(arr[0..3] == [10, 20, 30], "half-open range slice")
    assert(arr[-2:] == [40, 50], "negative open-ended slice")

    let doubled = arr.map((x) => x * 2).filter((x) => x >= 60)
    assert(doubled == [60, 80, 100], "functional array methods")

    let payload = {
        tag: "ok",
        meta: { nested_id: 99 },
        items: [1, 2, 3, 4, 5],
    }
    let { tag, meta: { nested_id: id }, items: [_, ...tail] } = payload
    let [head, ...mid, last] = arr

    assert(tag == "ok" && id == 99, "nested renamed record destructuring")
    assert(tail == [2, 3, 4, 5], "nested list destructuring with wildcard and rest")
    assert(head == 10 && mid == [20, 30, 40] && last == 50, "middle rest destructuring")

    print("id={id} tail={tail} mid={mid} doubled={doubled}")
}
```

Output:

```text
id=99 tail=[2, 3, 4, 5] mid=[20, 30, 40] doubled=[60, 80, 100]
```

Verified test: `Arrays, Slicing, and Nested Destructuring` (`0319902d2355`).
