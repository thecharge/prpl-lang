# Chapter 4: Lists (Arrays), Slices, Records, and Destructuring
A `list` is PRPL's ordered array type: `[10, 20, 30]`.
A `record` is a named-field object: `{ name: "Ada", age: 36 }`.
Both are immutable by default and expose `.len` and `.is_empty`.

## Indexing and Slicing
Use `..` to exclude the end index and `..=` to include it.
Negative indices count from the end (`arr[-1]` is the last item).

| Syntax | Meaning | Result on `[10, 20, 30, 40, 50]` |
| :--- | :--- | :--- |
| `arr[1]` | Single item (0-based) | `20` |
| `arr[-1]` | Last item | `50` |
| `arr[0..3]` | Exclusive slice | `[10, 20, 30]` |
| `arr[1..=2]` | Inclusive slice | `[20, 30]` |
| `arr[-2..]` | Last two items | `[40, 50]` |
| `arr[::-1]` | Reversed copy | `[50, 40, 30, 20, 10]` |
| `arr[0..5:2]` | Step by 2 | `[10, 30, 50]` |

## Destructuring and Rest (`...`)
Unpack record fields by name and list elements by position.
Use `...rest` to collect remaining items into a sub-list.

```prpl
test "Core Types, Unified Slices, and Nested Destructuring" {
    let arr = [10, 20, 30, 40, 50]
    assert(arr[1] == 20 && arr[-1] == 50, "positive and negative indexing")
    assert(arr[0..3] == [10, 20, 30] && arr[1..=2] == [20, 30], "half-open and inclusive slices")
    assert(arr[-2..] == [40, 50], "open-ended negative slice")
    assert(arr[-1..=2] == [50, 40, 30], "descending negative inclusive slice")
    assert(arr[::-1] == [50, 40, 30, 20, 10], "full reverse step slice")
    assert(arr[0..5:2] == [10, 30, 50], "positive step slice")
    assert("prpl"[::-1] == "lprp", "reverse text slice")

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

Verified test: `Core Types, Unified Slices, and Nested Destructuring` (`3ae8b6cb0a24`).
