# Check file permissions
A permission mask stores several yes or no answers in one integer.
Assign reading to bit zero and writing to bit one. A file with both permissions has mask three.
Clear the write bit with `& ~write_bit`. Check the remaining mask before granting access.
> **Why PRPL does this:** Explicit bitwise operators and `bool?` optionals separate missing values from `false`.
A plain Boolean combines conditions with `or` or `||`. An optional Boolean only takes the default when missing.
## Common Errors
Mixing `bool` and `int` in a mask expression fails with `E005`. Compare masks explicitly with `!= 0`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=bGV0IHIgPSAxCmxldCB3ID0gMSA8PCAxCmxldCBtYXNrID0gKHIgfCB3KSAmIH53CmFzc2VydCgobWFzayAmIHIpICE9IDAgJiYgKG1hc2sgJiB3KSA9PSAwKQpwcmludChgbWFzaz17bWFza31gKQo&level=1).
## Exercise
Add `exec_bit = 1 << 2`, combine it with `read_bit`, and assert `(mask & exec_bit) != 0`.
<details><summary>Show solution</summary> `let exec_bit = 1 << 2`</details>

```prpl
test `Check file permissions` {
    let read_bit = 1
    let write_bit = 1 << 1
    let flags = read_bit | write_bit
    let limited = flags & ~write_bit
    let can_read = (limited & read_bit) != 0
    let can_write = (limited & write_bit) != 0
    let override: bool? = false
    let missing: bool? = null
    let allowed = can_write or can_read
    assert(allowed == (can_write || can_read))
    assert((flags xor write_bit) == limited)
    assert((override or allowed) == false)
    assert(missing or allowed)
    assert((-8 >> 2) == -2 && (-1 >>> 63) == 1)
    print(`mask={limited} read={can_read} write={can_write} allowed={allowed}`)
}
```

Output:

```text
mask=1 read=true write=false allowed=true
```

Verified test: `Check file permissions` (`a1528ddeb901`).
