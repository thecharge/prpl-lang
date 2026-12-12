# Chapter 4: Core Types, Unified Slices, and Destructuring
PRPL combines Python-style slicing with TypeScript-style nested destructuring.
Every core type exposes clean Day-1 properties (`.len`, `.is_empty`, `.abs`) and immutable methods.

## Unified Range and Slice Syntax
Both `for` loops and `[...]` slices use `..` (half-open) and `..=` (inclusive).
The `...` token is reserved exclusively for spread, rest patterns, and variadic arguments.

| Syntax | Meaning | Example on `[10, 20, 30, 40, 50]` |
| :--- | :--- | :--- |
| `arr[1]` | Single element (0-based) | `20` |
| `arr[-1]` | Last element via negative index | `50` |
| `arr[0..3]` | Half-open slice | `[10, 20, 30]` |
| `arr[1..=2]` | Inclusive slice | `[20, 30]` |
| `arr[-2..]` | Last two elements | `[40, 50]` |

```prpl
test "Core Types, Unified Slices, and Nested Destructuring" {
    let arr = [10, 20, 30, 40, 50]
    assert(arr[1] == 20 && arr[-1] == 50, "positive and negative indexing")
    assert(arr[0..3] == [10, 20, 30] && arr[1..=2] == [20, 30], "half-open and inclusive slices")
    assert(arr[-2..] == [40, 50], "open-ended negative slice")

    let payload = {
        tag: "ok",
        meta: { nested_id: 99 },
        items: [1, 2, 3, 4, 5],
    }
    let { tag, meta: { nested_id: id }, items: [_, ...tail] } = payload
    let [head, ...mid, last] = arr

    assert(tag == "ok" && id == 99 && tail == [2, 3, 4, 5], "nested record and list destructuring")
    assert(head == 10 && mid == [20, 30, 40] && last == 50, "middle rest destructuring")
    print("id={id} tail={tail} mid={mid}")
}
```

Output:

```text
id=99 tail=[2, 3, 4, 5] mid=[20, 30, 40]
```

Verified test: `Core Types, Unified Slices, and Nested Destructuring` (`33d3097e37d1`).
