# Chapter 15: Distributed `@stage`, `@checkpoint`, and Multi-Node Recovery
Scale from multi-core loops on one host to multi-node TCP pipelines with zero glue code.
> **Why PRPL does this:** Built-in `@stage`, `@checkpoint`, and `@span` replace fragile RPC boilerplate with typed, resumable stages.
## Distributed Primitives
| Primitive | Purpose | Failure Handling |
| :--- | :--- | :--- |
| `for x in xs cap N` | Bounded M:N parallel loop on one host | Preserves input order and stops on fault |
| `@stage` | Remote TCP RPC worker stage | Caller handles `NodeError` with `or` |
| `@checkpoint` | Persists stage return values to JSON | Resume with `prpl resume state.json` |
| `@span` | Emits linked OpenTelemetry traces | Connects coordinator and worker spans |
## Common Errors
Calling a `@stage` function without `or` leaves `NodeError` unhandled. Using `@stage` below Level 3 fails with `E030`.
Serve any stage over TCP with `./app --serve-stage book_score --listen 127.0.0.1:9001`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=QHN0YWdlKGBzdW1fYmF0Y2hgKQpmbiBzdW1fYmF0Y2goeHM6IGludFtdKTogaW50IHsgcmV0dXJuIHhzLnN1bSgpIH0KbGV0IHNjb3JlcyA9IGZvciBiIGluIFtbMTAsIDIwXSwgWzMwLCA0MF0sIFsxMCwgMzBdXSBjYXAgMiB7IHlpZWxkIHN1bV9iYXRjaChiKSBvciAwIH0KYXNzZXJ0KHNjb3Jlcy5zdW0oKSA9PSAxNDApCnByaW50KHNjb3JlcykK&level=3).
## Exercise
Add a fourth batch `[10, 30]` and assert that `book_finalize_total` returns `400`.
<details><summary>Show solution</summary> See the verified example above.</details>

```prpl
@stage(`book_score`)
@span
@allow_mutation(`sum integer values inside stage worker`)
fn book_score_batch(values: int[]): int {
    let mut sum = 0
    for v in values { sum += v }
    return sum
}

@stage(`book_finalize`)
@checkpoint
@span
fn book_finalize_total(scores: int[]): int { return scores.sum() }

test `Distributed Stage with Bounded Fallback` {
    let batches = [[10, 20, 30], [40, 50], [60, 70, 80]]
    let scores = for b in batches cap 2 { yield book_score_batch(b) or 0 }
    let total = book_finalize_total(scores) or 0
    assert(scores.len == 3 && scores == [60, 90, 210], `ordered stage scores match batches`)
    assert(total == 360, `checkpointed finalize stage returns total`)
    print(`stage_scores={scores} stage_total={total}`)
}
```

Output:

```text
stage_scores=[60, 90, 210] stage_total=360
```

Verified test: `Distributed Stage with Bounded Fallback` (`6a5556b4df83`).
