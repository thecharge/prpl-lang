# Chapter 9: Lazy Streams, JSONL Pipelines, and Streaming Writers
A `: yield T` function is a lazy generator that produces one item at a time.
Chain streams with `|>` (`filter`, `map`, `take`) so memory stays O(1).

## True Streaming Validated File Writers
Stream validated rows directly to disk without buffering the whole file in RAM:
`write_csv`, `write_psv`, `write_tsv`, `write_json`, and `write_jsonl`.

## Step-by-Step: Stream a Typed JSONL File
1. Open a JSONL file lazily with `read_lines(path)`.
2. Decode and validate each line with `json.decode(line)` and `as EventRow`, using `or skip` on bad lines.
3. Filter and aggregate with O(1) memory.

```prpl
use `std/map`

use `std/json`

type EventRow = {
    id: int(1, 100000)
    kind: text(1, 32)
    amount: text(1, 32)
}

fn even_numbers(limit: int): yield int {
    for i in 0..limit {
        if i % 2 == 0 {
            yield i
        }
    }
}

@e2e

test `Lazy JSONL Streaming Pipeline and Safe Recovery` {
    let lines = read_lines(`data/events.jsonl`) or exit `missing events`
    let mut purchases = 0
    let mut skipped = 0
    let mut total = 0d
    for line in lines {
        let obj = json.decode(line)
        if is_err(obj) {
            skipped += 1
            skip
        }
        let row = obj as EventRow or skip
        if row.kind == `purchase` {
            purchases += 1
            let amt = row.amount as decimal or 0d
            total = total + amt
        }
    }
    let top_three = even_numbers(20)
        |> filter(x => x > 4)
        |> map(x => x * 10)
        |> take(3)
        |> collect()
    assert(purchases == 2 && skipped == 1 && total == 69.94d, `lazy JSONL stream with safe recovery`)
    assert(top_three == [60, 80, 100], `lazy generator pipeline`)
    print(`purchases={purchases} skipped={skipped} total={total} top={top_three}`)
}
```

Output:

```text
purchases=2 skipped=1 total=69.94 top=[60, 80, 100]
```

Verified test: `Lazy JSONL Streaming Pipeline and Safe Recovery` (`cc71461b0e6a`).
