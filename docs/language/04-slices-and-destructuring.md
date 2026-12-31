# Chapter 4: Lists, Slices, Spreads, Records, and Destructuring
A `list` is an ordered array (`[10, 20, 30]`).
A `record` is a named-field object (`{ name: \`Ada\`, age: 36 }`).
Both values are immutable by default and copy cleanly with `...` spreads.
> **Why PRPL does this:** Immutable spreads and checked slices prevent aliasing bugs and silent out-of-bounds reads.
## Common Errors
Indexing past the end of a list triggers fault `F002`.
Using a step of zero (`arr[::0]`) triggers fault `F003`.
## Step-by-Step: Order-Book Batching and Pagination
1. Slice pages with `arr[start..stop]`, `arr[1..=2]`, or reverse with `arr[::-1]`.
2. Merge batches with `[...a, ...b]` and update records with `{ ...base, key: val }`.
3. Unpack nested records and rest items with `let { meta: { nested_id: id }, items: [_, ...tail] } = payload`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=bGV0IHhzID0gWzEwLCAyMCwgMzAsIDQwLCA1MF0KbGV0IHBhZ2UxID0geHNbMi4uNF0KYXNzZXJ0KHBhZ2UxID09IFszMCwgNDBdKQpwcmludChwYWdlMSkK&level=1).
## Exercise
Return page 1 of size 2 from `[10, 20, 30, 40, 50]` and assert `[30, 40]`.
<details><summary>Show solution</summary> `let page1 = paginate_ids([10, 20, 30, 40, 50], 1, 2)`</details>

```prpl
use `std/text`

fn paginate_ids(items: int[], page: int, size: int): int[] {
    let start = page * size
    if start >= items.len { return [] }
    let mut end_idx = start + size
    if end_idx > items.len { end_idx = items.len }
    return items[start..end_idx]
}

test `Lists, Slices, Spreads, and Nested Destructuring` {
    let orders = [101, 102, 103, 104, 105]
    let page0 = paginate_ids(orders, 0, 2)
    let page1 = paginate_ids(orders, 1, 2)
    let merged = [...page0, 999, ...orders[-2..]]
    assert(page0 == [101, 102] && page1 == [103, 104], `pagination slices cleanly`)
    assert(merged == [101, 102, 999, 104, 105], `list spread combines slices`)
    assert(orders[1] == 102 && orders[-1] == 105, `positive and negative indexing`)
    assert(orders[1..=2] == [102, 103], `inclusive slice keeps end index`)
    assert(orders[::-1] == [105, 104, 103, 102, 101], `reverse step slice`)
    assert(`prpl`[::-1] == `lprp`, `reverse text slice`)
    let base_rec = { tag: `ok`, version: 1 }
    let extended = { ...base_rec, version: 2, active: true }
    let payload = { tag: extended.tag, meta: { nested_id: 99 }, items: [1, 2, 3, 4, 5] }
    let { tag, meta: { nested_id: id }, items: [_, ...tail] } = payload
    let [head, ...mid, last] = orders
    assert(extended.version == 2 && extended.active, `record spread overrides fields`)
    assert(tag == `ok` && id == 99 && tail == [2, 3, 4, 5], `nested record and list destructuring`)
    assert(head == 101 && mid == [102, 103, 104] && last == 105, `middle rest destructuring`)
    print(`id={id} page1={page1} merged={merged}`)
}
```

Output:

```text
id=99 page1=[103, 104] merged=[101, 102, 999, 104, 105]
```

Verified test: `Lists, Slices, Spreads, and Nested Destructuring` (`98df8fab7589`).
