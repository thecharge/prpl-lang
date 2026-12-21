# Chapter 5: Typed Schemas and Safe Validation
External input from files or HTTP arrives as untrusted `Data`.
Define a `type` schema with field bounds and defaults, then validate with `as`.

## Recover Safely Instead of Crashing
Always pair `as` with `or` to handle invalid rows cleanly.
Use `or return fallback` or `or skip` to keep running when one input fails.

```mermaid
flowchart LR
    Raw["Untrusted Input"] --> Cast["as Person"]
    Cast -->|Valid| Typed["Typed Person"]
    Cast -->|Invalid| Safe["or fallback / skip (no crash)"]
```

## Verified Schema and Recovery Example

```prpl
type Person = {
    name: text(1, 50)
    age: int(0, 150)
    city: text = "unknown"
}

@e2e

test "One-Pass CSV Schema Validation" {
    let people = read("data/people.csv") as Person[] or []
    let mut adults = 0
    for p in people {
        let { name, age, city } = p
        if age >= 18 {
            adults += 1
            print("{name} ({city}) is {age}")
        }
    }
    // Negative case: invalid input recovers safely with `or` instead of crashing.
    let bad_row = { name: "", age: 999 }
    let recovered = bad_row as Person or { name: "Guest", age: 0, city: "unknown" }
    assert(adults == 2 && recovered.name == "Guest", "valid CSV rows and safe error recovery")
    print("adults = {adults} / {people.len}")
}
```

Output:

```text
Ada (London) is 36
Chen (Taipei) is 41
adults = 2 / 4
```

Verified test: `One-Pass CSV Schema Validation` (`5e0d5b7f34a6`).
