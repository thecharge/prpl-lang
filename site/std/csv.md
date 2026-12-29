# `std/csv`

RFC 4180 CSV parser and serializer that pairs directly with typed `as Schema[]` validation.

## When to use

Use `std/csv` to read and write comma-separated tables safely.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `parse` | `csv.parse(s: text): record[]` | Parse CSV text with header row into records. |
| `write` | `csv.write(rows: record[]): text` | Format a list of records as canonical CSV text. |

## Errors, faults, and complexity

- **Errors and faults:** Malformed quotes or mismatched schema columns return `ValidationError`.
- **Complexity:** Parsing and serialization run in `O(n)` over input characters.

## Runnable example

```prpl
use `std/csv`
type Row = { id: int, name: text }
let rows = csv.parse(`id,name
1,Ada
`) as Row[] or exit `csv failed`
assert(rows.len == 1 && rows[0].name == `Ada`, `CSV parses typed row`)
print(rows[0].id, rows[0].name)
```

Back to [Standard Library Index](index.md).
