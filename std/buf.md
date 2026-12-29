# `std/buf`

Mutable list and text builders that freeze into immutable PRPL values.

## When to use

Use `std/buf` to append many items or string fragments without repeated copies.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `new` | `buf.new(): any[]` | Create an empty growable list buffer. |
| `push` | `buf.push(b: any[], item: any): any[]` | Append `item` to `b` and return the updated buffer. |
| `extend` | `buf.extend(b: any[], items: any[]): any[]` | Append all elements of `items` to `b`. |
| `len` | `buf.len(b: any[]): int` | Return the number of buffered items. |
| `is_empty` | `buf.is_empty(b: any[]): bool` | Return `true` when the buffer has zero items. |
| `freeze` | `buf.freeze(b: any[]): any[]` | Freeze the buffer into an immutable list value. |
| `text_new` | `buf.text_new(): text[]` | Create an empty arena-backed text builder. |
| `text_push` | `buf.text_push(b: text[], part: text): text[]` | Append a text chunk to the text builder. |
| `text_finish` | `buf.text_finish(b: text[]): text` | Join all buffered chunks into one text string in a single pass. |

## Errors, faults, and complexity

- **Errors and faults:** Invalid buffer handles trigger a runtime fault.
- **Complexity:** Appending runs in amortized `O(1)`. Freezing runs in `O(n)`.

## Runnable example

```prpl
use `std/buf`
let b = buf.extend(buf.push(buf.new(), 10), [20, 30])
let out = buf.freeze(b)
let t = buf.text_finish(buf.text_push(buf.text_push(buf.text_new(), `prpl-`), `std`))
assert(out == [10, 20, 30] && t == `prpl-std`, `buffers freeze cleanly`)
print(out, t)
```

Back to [Standard Library Index](index.md).
