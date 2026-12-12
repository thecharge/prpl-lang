# Chapter 10: Physical Units and Compile-Time Dimensions
Attach physical units like `<m>`, `<s>`, `<kg>`, and `<MB>` directly to numeric values.
The compiler checks dimensional algebra at compile time and erases unit overhead completely at runtime.
Adding meters to seconds fails before compilation finishes instead of failing in production.

```prpl
test "Physical Unit Algebra" {
    let dist = 100.0<m>
    let elapsed = 10.0<s>
    let speed = dist / elapsed
    assert(speed == 10.0<m/s>, "meters divided by seconds equals m/s")
    print("speed={speed}")
}
```

Output:

```text
speed=10.0 m/s
```

Verified test: `Physical Unit Algebra` (`18cd70b9de8e`).
