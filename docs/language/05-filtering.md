# Chapter 5: Filtering Verified Records
Loops filter typed records without manual memory management.
Scoped buffers free automatically on exit.

```prpl
test "Filtering Verified Records" {
    let people = read("../prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/data/people.csv") as Person[] or exit "missing people.csv"
    let mut min_age = 999
    for p in people {
        if p.age < min_age {
            min_age = p.age
        }
    }
    assert(min_age == 12, "youngest age is 12")
    print("youngest = {min_age}")
}
```

Output:

```text
youngest = 12
```

Verified test: `Filtering Verified Records` (`36454f2f3f3d`).
