# Chapter 4: Lists, Slices, Spreads, Records, and Destructuring
A `list` is an ordered array (`[10, 20, 30]`).
A `record` is a named-field object (`{ name: \`Ada\`, age: 36 }`).
Both are immutable by default and support `...` spreads.

## Step-by-Step: Slicing, Spreading, and Destructuring
1. Slice with `arr[0..3]` (exclusive), `arr[1..=2]` (inclusive), or `arr[::-1]` (reverse).
2. Combine lists with `[...a, ...b]` and extend records with `{ ...base, key: val }`.
3. Unpack nested records and lists with `let { a, items: [head, ...tail] } = obj`.

```prpl
test `Lists, Slices, Spreads, and Nested Destructuring` {
    let arr = [10, 20, 30, 40, 50]
    let combined = [...arr[0..2], 99, ...arr[-2..]]
    assert(combined == [10, 20, 99, 40, 50], `list spread combines slices`)
    assert(arr[1] == 20 && arr[-1] == 50, `positive and negative indexing`)
    assert(arr[0..3] == [10, 20, 30] && arr[1..=2] == [20, 30], `half-open and inclusive slices`)
    assert(arr[::-1] == [50, 40, 30, 20, 10], `full reverse step slice`)
    assert(`prpl`[::-1] == `lprp`, `reverse text slice`)

    let base_rec = { tag: `ok`, version: 1 }
    let extended = { ...base_rec, version: 2, active: true }
    let payload = {
        tag: extended.tag,
        meta: { nested_id: 99 },
        items: [1, 2, 3, 4, 5],
    }
    let { tag, meta: { nested_id: id }, items: [_, ...tail] } = payload
    let [head, ...mid, last] = arr

    assert(extended.version == 2 && extended.active, `record spread overrides fields`)
    assert(tag == `ok` && id == 99 && tail == [2, 3, 4, 5], `nested record and list destructuring`)
    assert(head == 10 && mid == [20, 30, 40] && last == 50, `middle rest destructuring`)
    print(`id={id} tail={tail} combined={combined}`)
}
```

Output:

```text
id=99 tail=[2, 3, 4, 5] combined=[10, 20, 99, 40, 50]
```

Verified test: `Lists, Slices, Spreads, and Nested Destructuring` (`729fcd2d08a1`).
