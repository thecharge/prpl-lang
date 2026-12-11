# Chapter 5: Typed Schemas and One-Pass Validation
Record types declare exact numeric bounds, text lengths, and default field values.
Outside files return opaque `Data` that cannot be used until validated with `as`.
The `as` operator validates JSON or CSV in one pass with field-path errors.

## Validation Pipeline
```mermaid
flowchart LR
    Raw["read(file) -> Data (Tainted)"] --> Cast["as Person[]"]
    Cast -->|Valid| Typed["Typed Person[]"]
    Cast -->|Invalid| Err["ValidationError handled by or"]
```

```prpl
test "Types and Data Validation" {
    let people = read("../prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/data/people.csv") as Person[] or exit "missing people.csv"
    let mut adults = 0
    for p in people {
        let { name, age, city } = p
        if age >= 18 {
            adults += 1
            print("{name} ({city}) is {age}")
        }
    }
    assert(adults == 2, "two adults in sample")
    print("adults = {adults} / {people.len}")
}
```

Output:

```text
Ada (London) is 36
Chen (Taipei) is 41
adults = 2 / 4
```

Verified test: `Types and Data Validation` (`10d649f49c85`).
