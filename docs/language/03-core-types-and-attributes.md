# Chapter 3: Core Types and Day-1 Attributes
PRPL separates integers, floats, text, lists, records, and external data strictly.
Every core type exposes built-in attributes and methods from day one.

## Core Types Reference
| Type | Examples | Key Attributes and Methods |
| --- | --- | --- |
| `int` | `42`, `-7`, `0xff` | `.abs`, `.is_even`, `.is_odd`, `.sign`, `.min()`, `.max()`, `.clamp()`, `.to_float()`, `.to_text()` |
| `float` | `3.14`, `-2.5` | `.abs`, `.floor`, `.ceil`, `.round`, `.is_finite`, `.sqrt()`, `.clamp()`, `.to_int()`, `.to_text()` |
| `bool` | `true`, `false` | `.to_int()`, `.to_text()` |
| `text` | `"hi"`, `` `multi` `` | `.len`, `.byte_len`, `.is_empty`, `.chars`, `.lines`, `.upper()`, `.lower()`, `.trim()`, `.split()`, `.replace()`, `.contains()`, `.starts_with()`, `.ends_with()`, `.slice()` |
| `T[]` | `[1, 2, 3]` | `.len`, `.is_empty`, `.first`, `.last`, `.map()`, `.filter()`, `.reduce()`, `.find()`, `.some()`, `.every()`, `.slice()`, `.take()`, `.drop()`, `.chunk()`, `.reverse()`, `.sort()`, `.unique()`, `.flatten()`, `.contains()`, `.index_of()`, `.push()`, `.concat()`, `.join()`, `.sum()`, `.min()`, `.max()`, `.enumerate()`, `.zip()` |
| `record` | `{ a: 1, b: 2 }` | `.keys`, `.values`, `.len`, `.entries()`, `.has()`, `.get()`, `.merge()` |
| `Data` | `read("f.csv")` | Opaque untrusted input that must pass through `as T` |
| `Ring<T>` | `mem.ring(8)` | Fixed-size circular buffer with flat memory |
| `Board<T>` | `board.new()` | MVCC key-value board for safe parallel sharing |

## Verified Core Type Operations
Every method below returns a new value without mutating inputs.

```prpl
test "Core Types and Day-1 Attributes" {
    let n = -7
    let f = -3.7
    let s = "  Hello PRPL  "
    let rec = { name: "Ada", role: "engineer" }

    assert(n.abs == 7 && n.is_odd && n.clamp(-5, 5) == -5, "int attributes work")
    assert(f.floor == -4 && f.ceil == -3 && 9.0.sqrt() == 3.0, "float attributes work")
    assert(s.trim().upper() == "HELLO PRPL", "text methods chain cleanly")
    assert(rec.has("name") && rec.len == 2, "record attributes work")
    assert(rec.merge({ city: "London" }).len == 3, "record merge returns updated copy")

    print("int={n.abs} float={f.round} text={s.trim().lower()} keys={rec.keys}")
}
```

Output:

```text
int=7 float=-4 text=hello prpl keys=["name", "role"]
```

Verified test: `Core Types and Day-1 Attributes` (`bcbd9b6d1bf0`).
