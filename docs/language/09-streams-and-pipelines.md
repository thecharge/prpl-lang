# Chapter 9: Lazy Streams, JSONL Pipelines, and Streaming Writers
A `: yield T` function is a lazy generator that produces one item at a time.
Chain streams with `|>` (`filter`, `map`, `take`) so memory stays O(1).
> **Why PRPL does this:** Lazy generators and streaming writers process huge logs in bounded RAM without buffering entire files.
## True Streaming Validated File Writers
Stream validated rows directly to disk without buffering the whole file in RAM:
`write_csv`, `write_psv`, `write_tsv`, `write_json`, and `write_jsonl`.
## Common Errors
Unvalidated JSON lines fail `as EventRow`. Use `or skip` to count and bypass malformed rows safely.
## Step-by-Step: Read JSONL, Aggregate, and Stream Output
1. Open `data/events.jsonl` lazily with `read_lines(path)`.
2. Decode and validate each line with `json.decode(line)` and `as EventRow`.
3. Stream a typed summary record to disk with `write_jsonl` inside a temporary directory.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=Zm4gZXZlbnMobjogaW50KTogeWllbGQgaW50IHsgZm9yIGkgaW4gMC4ubiB7IGlmIGkgJSAyID09IDAgeyB5aWVsZCBpIH0gfSB9CmxldCB0b3AgPSBldmVucygyMCkgfD4gZmlsdGVyKHggPT4geCA-IDQpIHw-IG1hcCh4ID0-IHggKiAxMCkgfD4gdGFrZSg0KSB8PiBjb2xsZWN0KCkKYXNzZXJ0KHRvcCA9PSBbNjAsIDgwLCAxMDAsIDEyMF0pCnByaW50KHRvcCkK&level=2).
## Exercise
Change `take(3)` to `take(4)` on `even_numbers(20)` and assert `[60, 80, 100, 120]`.
<details><summary>Show solution</summary> Replace `take(3)` with `take(4)` and assert `[60, 80, 100, 120]`.</details>

```prpl
use `std/map`

use `std/json`

use `std/text`

use `std/data`

use `std/decimal`

use `std/testing`

type EventRow = { id: int(1, 100000), kind: text(1, 32), amount: text(1, 32) }

fn even_numbers(limit: int): yield int {
    for i in 0..limit {
        if i % 2 == 0 { yield i }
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
    let dir = testing.tempdir() or exit `tempdir failed`
    let out_path = `{dir}/summary.jsonl`
    write_jsonl([{ purchases: purchases, skipped: skipped, total: `{total}` }], out_path) or exit `write_jsonl failed`
    let saved = text(read(out_path) or exit `read summary failed`)
    let top_three = even_numbers(20) |> filter(x => x > 4) |> map(x => x * 10) |> take(3) |> collect()
    assert(purchases == 2 && skipped == 1 && total == 69.94d, `lazy JSONL stream with safe recovery`)
    assert(saved.contains(`"purchases":2`), `write_jsonl persisted summary row`)
    assert(top_three == [60, 80, 100], `lazy generator pipeline`)
    print(`purchases={purchases} skipped={skipped} total={total} top={top_three}`)
}
```

Output:

```text
purchases=2 skipped=1 total=69.94 top=[60, 80, 100]
```

Verified test: `Lazy JSONL Streaming Pipeline and Safe Recovery` (`0d917984617c`).
