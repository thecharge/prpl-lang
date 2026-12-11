# Chapter 2: Types and Data Validation
Record types define exact bounds and default values.
The `as` operator validates outside CSV data in one pass.

```prpl
test "Types and Validation" {
    let people = read("../prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/data/people.csv") as Person[] or exit "missing people.csv"
    let mut adults = 0
    for p in people {
        if p.age >= 18 {
            adults += 1
            print("{p.name} ({p.city}) is {p.age}")
        }
    }
    assert(adults == 2, "two adults in sample")
    print("adults = {adults} / {len(people)}")
}
```

Output:

```text
Ada (London) is 36
Chen (Taipei) is 41
adults = 2 / 4
```

Verified test: `Types and Validation` (`140ccce8b630`).
