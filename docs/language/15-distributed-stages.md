# Chapter 15: Distributed `@stage`, `@checkpoint`, and Multi-Node Recovery
Scale from multi-core loops on one host to multi-node TCP pipelines with zero glue code.
## Distributed Primitives
| Primitive | Purpose | Failure Handling |
| :--- | :--- | :--- |
| `for x in xs cap N` | Bounded M:N parallel loop on one host | Preserves input order and stops on fault |
| `@stage` | Remote TCP RPC worker stage | Caller handles `NodeError` with `or` |
| `@checkpoint` | Persists stage return values to JSON | Resume with `prpl resume state.json` |
| `@span` | Emits linked OpenTelemetry traces | Connects coordinator and worker spans |
## Common Errors
Calling a remote `@stage` without an `or` fallback leaves `NodeError` unhandled.
Always attach `or fallback` so a dropped worker never crashes the coordinator.
## Step-by-Step: Two-Stage `@stage`, `@checkpoint`, and `@span` Pipeline
1. Fan out three batches across `book_score_batch` using `cap 2` and `or 0` fallback.
2. Pass the ordered scores into `@checkpoint` stage `book_finalize_total`.
3. Serve any stage over TCP with `./app --serve-stage book_score --listen 127.0.0.1:9001`.
## Exercise
Add a fourth batch `[10, 30]` and assert that `book_finalize_total` returns `400`.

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
    let scores = for b in batches cap 2 {
        yield book_score_batch(b) or 0
    }
    let total = book_finalize_total(scores) or 0
    assert(scores == [60, 90, 210], `ordered per-batch stage totals`)
    assert(total == 360, `checkpointed finalize stage sums all batches`)
    print(`stage_scores={scores} stage_total={total}`)
}
```

Output:

```text
stage_scores=[60, 90, 210] stage_total=360
```

Verified test: `Distributed Stage with Bounded Fallback` (`a522c9b1ecc2`).
