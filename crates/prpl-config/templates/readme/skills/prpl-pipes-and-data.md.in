---
name: prpl-pipes-and-data
description: Build PRPL pipe (|>) data pipelines, yield generators, and typed std/data codec decoders.
---

# PRPL Pipes, Generators, and Data Codecs

Chain transformations left-to-right with `|>` and stream unbounded inputs lazily with `yield` generators.
Never hand-split JSON, YAML, CSV, PSV, TSV, or TOML; decode with `std/data`, `std/json`, `std/text`, and `std/regex`.

## Streaming and Typed Decoding

- **Generators (`yield`)**: return `: yield T` to emit values lazily on demand.
- **Pipe operator (`|>`)**: compose `filter`, `map`, `take`, and `collect` without intermediate copies.
- **First-class `std/data`**: `data.parse(raw, fmt)` and `data.format(val, fmt)` support `json`, `jsonl`, `yaml`, `csv`, `psv`, `tsv`, and `toml` config workflows; validate immediately with `as Type or ...`.

```prpl
use `std/data`

type Item = { name: text, qty: int }

fn evens(limit: int): yield int {
    for i in 0..limit {
        if i % 2 == 0 {
            yield i
        }
    }
}

let top = evens(12)
    |> filter(x => x > 2)
    |> map(x => x * 10)
    |> take(3)
    |> collect()
assert(top == [40, 60, 80], `pipe generator`)

let doc = data.parse(`name,qty\nbolt,4\nnut,9`, `csv`) or exit `bad csv`
let rows = doc as Item[] or exit `bad schema`
assert(rows[0].name == `bolt` && rows[0].qty == 4, `typed csv decode`)
```
