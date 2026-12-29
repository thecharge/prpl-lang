# `std/json`

Strict RFC 8259 JSON parser, decoder, and serializer.

## When to use

Use `std/json` for API payloads, config files, and structured logs.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `parse` | `json.parse(s: text): Data or ValidationError` | Validate JSON text as opaque Data for schema conversion with 'as T'. |
| `decode` | `json.decode(s: text): any or ValidationError` | Decode dynamic JSON text into PRPL records, lists, numbers, booleans, text, or null. |
| `format` | `json.format(val: T): text` | Format a PRPL value as canonical JSON text. |

## Errors, faults, and complexity

- **Errors and faults:** Malformed JSON returns `ValidationError`.
- **Complexity:** Parsing and formatting run in `O(n)` over input bytes.

## Runnable example

```prpl
use `std/json`
let obj = json.decode(`\{"ok":true,"n":7}`) or exit `decode failed`
let raw = json.format({ ok: true, n: 7 })
assert(obj.ok && obj.n == 7 && raw.contains(`"n":7`), `JSON round-trips cleanly`)
print(raw)
```

Back to [Standard Library Index](index.md).
