# Chapter 5: Collections and Loops
Lists and records work cleanly with loops and helper functions.
Keep transformations short and easy to read.

```prpl
test "Collections and Loops" {
    let nums = [10, 20, 30, 40]
    let mut total = 0
    for n in nums {
        total += n
    }
    assert(total == 100, "list total is 100")
    print("count={len(nums)} total={total}")
}
```

Output:

```text
count=4 total=100
```

Verified test: `Collections and Loops` (`c8563f372ef3`).
