# `std/data`

Unified multi-format codec (`json`, `jsonl`, `yaml`, `csv`, `psv`, `tsv`, `toml`) for `Data`.

## When to use

Use `std/data` when switching formats cleanly with `data.parse` and `data.format`.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `parse` | `data.parse(input: text, format: text): Data or ValidationError` | Decode CSV, PSV, TSV, JSONL, JSON, or YAML for schema validation. |
| `format` | `data.format(value: T, format: text): text or ValidationError` | Serialize a data value for writing to a file. |

## Errors, faults, and complexity

- **Errors and faults:** Unsupported format names or syntax errors return `ValidationError`.
- **Complexity:** Parsing and formatting run in `O(n)` over input size.

## Runnable example

```prpl
use `std/data`
type Cfg = { port: int }
let parsed = data.parse(`\{"port":8080}`, `json`) or exit `parse failed`
let cfg = parsed as Cfg or exit `schema failed`
assert(cfg.port == 8080, `std/data decodes JSON into typed record`)
print(cfg.port)
```

Back to [Standard Library Index](index.md).
