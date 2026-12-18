# Chapter 5: Typed Schemas and One-Pass Data Validation
Reading an external file returns opaque `Data` that your code cannot touch until validated.
Define a `type` schema with numeric bounds, text length limits, and default values.
Apply `as Person[]` to validate CSV or JSON in a single pass with clear field-path errors.

```mermaid
flowchart LR
    Raw["read(file) -> Data (Untrusted)"] --> Cast["as Person[]"]
    Cast -->|Valid| Typed["Typed Person[]"]
    Cast -->|Invalid| Err["ValidationError handled by or"]
```

```prpl
type Person = {
    name: text(1, 50)
    age: int(0, 150)
    city: text = "unknown"
}

@e2e

test "One-Pass CSV Schema Validation" {
    let people = read("data/people.csv") as Person[] or exit "missing data/people.csv"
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

Verified test: `One-Pass CSV Schema Validation` (`11761ed80ea1`).
