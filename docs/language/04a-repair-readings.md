# Repair one bad reading
The sensor reported 300 instead of 30. The third reading has index two because indexing starts at zero.
Copy the two readings before it with `[..2]`. Resume at index three with `[3..]`.
Spread both slices into a new list with the correction between them. The original stays available for comparison.
> **Why PRPL does this:** Returning a new corrected list preserves the original audit trail without in-place mutation.
## Check the boundaries
The end of `[..2]` is exclusive. Including index two with `[..=2]` would keep the bad reading.
Equal endpoints give an empty slice. Omit both endpoints to copy the full list.
## Common Errors
A zero slice step (`readings[::0]`) traps with `F003`. Out-of-range indexing traps with `F002`.
## Record the revision
Fields after a spread replace earlier values. The revision changes while the nested station stays the same.
Unpack the station and the readings in one statement. The missing unit defaults to Celsius.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=bGV0IHJlYWRpbmdzID0gWzEwLCAyMCwgMzAwLCA0MCwgNTBdCmxldCBmaXhlZCA9IFsuLi5yZWFkaW5nc1suLjJdLCAzMCwgLi4ucmVhZGluZ3NbMy4uXV0KYXNzZXJ0KGZpeGVkID09IFsxMCwgMjAsIDMwLCA0MCwgNTBdKQpwcmludChmaXhlZCkK&level=1).
## Exercise
Replace index `0` in `[10, 20, 30]` with `15` using `correct(...)` and assert `[15, 20, 30]`.
<details><summary>Show solution</summary> `let fixed = correct([10, 20, 30], 0, 15)`</details>

```prpl
use `std/text`

type Station = { name: text, unit?: text }

fn correct(values: int[], index: int, replacement: int): int[] {
    if index < 0 || index >= values.len { return values }
    return [...values[..index], replacement, ...values[index + 1..]]
}

test `Repair one bad reading` {
    let readings = [10, 20, 300, 40, 50]
    let fixed = correct(readings, 2, 30)
    assert(readings[..=2] == [10, 20, 300])
    assert(fixed == [10, 20, 30, 40, 50])
    assert(fixed[2..2] == [] && fixed[..] == fixed)
    assert(correct(readings, -1, 0) == readings)
    assert(correct(readings, 5, 0) == readings)
    let station: Station = { name: `west` }
    let report = { station: station, values: readings, revision: 1 }
    let updated = { ...report, values: fixed, revision: 2 }
    let { station: { name, unit }, values: [first, ...middle, last] } = updated
    let scale = unit or `C`
    assert(report.revision == 1 && updated.revision == 2)
    assert(middle == [20, 30, 40] && scale == `C`)
    print(`{name} v{updated.revision} {first}..{last} {scale}`)
    print(`corrected={fixed} reverse_sample={fixed[::-2]}`)
}
```

Output:

```text
west v2 10..50 C
corrected=[10, 20, 30, 40, 50] reverse_sample=[50, 30, 10]
```

Verified test: `Repair one bad reading` (`b72e841bba4b`).
