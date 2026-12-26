# Chapter 15: Distributed `@stage`, `@checkpoint`, and Multi-Node Recovery
Scale from multi-core loops on one machine to multi-node TCP pipelines without changing business logic.

## Distributed Primitives

| Primitive | Purpose | Failure Handling |
| :--- | :--- | :--- |
| `for x in xs cap N` | Bounded M:N parallel loop on one host | Preserves input order and stops on fault |
| `@stage` | Remote TCP RPC worker stage | Caller handles `NodeError` with `or` |
| `@checkpoint` | Persists stage return values to JSON | Resume with `prpl resume state.json` |
| `@span` | Emits linked OpenTelemetry traces | Connects coordinator and worker spans |

## Step-by-Step: Combine Bounded `cap` and `@stage`
1. Annotate remote work with `@stage` and handle failures with `or`.
2. Run independent batches in parallel using `cap`.
3. Serve any stage over TCP with `./app --serve-stage name --listen 127.0.0.1:9001`.

```prpl
@stage(`book_score`)
fn book_score_batch(values: int[]): int {
    @allow_mutation(`sum integer values inside stage worker`)
    let mut sum = 0
    for v in values {
        sum += v
    }
    return sum
}

test `Distributed Stage with Bounded Fallback` {
    let batches = [[10, 20, 30], [40, 50], [60, 70, 80]]
    let scores = for b in batches cap 2 {
        yield book_score_batch(b) or 0
    }
    let total = scores[0] + scores[1] + scores[2]
    assert(total == 360, `distributed stage sums all three batches`)
    print(`stage_total={total}`)
}
```

Output:

```text
stage_total=360
```

Verified test: `Distributed Stage with Bounded Fallback` (`a276aaa89d02`).
