# `std/html`

Context-safe HTML entity escaping to prevent XSS in rendered templates.

## When to use

Use `std/html` before interpolating untrusted text into HTML documents.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `escape` | `html.escape(s: text): text` | Escape HTML special characters (XSS sanitizer). |

## Errors, faults, and complexity

- **Errors and faults:** Never fails on valid UTF-8 text.
- **Complexity:** Escaping runs in `O(n)` time over input length.

## Runnable example

```prpl
use `std/html`
let safe = html.escape(`<b>"hi"</b>`)
assert(safe == `&lt;b&gt;&quot;hi&quot;&lt;/b&gt;`, `escapes angle brackets and quotes`)
print(safe)
```

Back to [Standard Library Index](index.md).
