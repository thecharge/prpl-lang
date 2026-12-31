# Choose keys for a report
The index in `Test` applies to every field. An integer index would reject the text in `key_name`.
Widen it to include the literal or separate the counters as in `Report`.
A dynamic read can miss. Here a missing counter contributes zero.
> **Why PRPL does this:** Mapped types (`[key in State]`) catch missing report keys at compile time instead of runtime.
When you know all the keys, list them once in `State`. The mapped type requires one count per state.
The patch copies the value types and makes each key optional. Applying it changes only the waiting count.
## Common Errors
Omitting a required key from `Counts` fails type checking with `E005`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dHlwZSBTdGF0ZSA9IGByZWFkeWAgfCBgd2FpdGluZ2AgfCBgZmFpbGVkYAp0eXBlIENvdW50cyA9IHsgW2sgaW4gU3RhdGVdOiBpbnQgfQpsZXQgYzogQ291bnRzID0geyByZWFkeTogMywgd2FpdGluZzogMSwgZmFpbGVkOiAwIH0KYXNzZXJ0KGMucmVhZHkgPT0gMykKcHJpbnQoYy53YWl0aW5nKQo&level=1).
## Exercise
Apply `{ failed: 1 }` as a `Patch<Counts>` onto `saved` and assert `next.failed == 1`.
<details><summary>Show solution</summary> `let patch: Patch<Counts> = { failed: 1 }`</details>

```prpl
use `std/text`

type Test = { [`test`]: int, [key: text]: int | `value`, `key_name`: `value` }

type Report = { test: int, key_name: `value`, counts: { [key: text]: int } }

type State = `ready` | `waiting` | `failed`

type Counts = { [key in State]: int }

type Patch<T> = { [key in keyof T]?: T[key] }

test `Choose keys for a report` {
    let row: Test = { test: 2, key_name: `value`, retries: 3 }
    let label: `value` = row[`key_name`]
    let report: Report = { test: 2, key_name: label, counts: { retries: 3 } }
    let retries = report.counts[`retries`] or 0
    let errors = report.counts[`errors`] or 0
    let saved: Counts = { ready: 3, waiting: 1, failed: 0 }
    let patch: Patch<Counts> = { waiting: 2 }
    let next: Counts = { ...saved, ...patch }
    assert(retries == 3 && errors == 0)
    assert(next.ready == 3 && next.waiting == 2 && next.failed == 0)
    print(`label={label} retries={retries} errors={errors} waiting={next.waiting}`)
}
```

Output:

```text
label=value retries=3 errors=0 waiting=2
```

Verified test: `Choose keys for a report` (`b024310e2373`).
