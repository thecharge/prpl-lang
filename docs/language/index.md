# PRPL Language Guide

```mermaid
flowchart LR
    n0["Hello World and First Function"]
    n1["Bindings, Functions, and Checked Math"]
    n0 --> n1
    n2["Raw Backticks, Multiline Text, and Streamable Text"]
    n1 --> n2
    n3["Core Types, Unified Slices, and Nested Destructuring"]
    n2 --> n3
    n4["One-Pass CSV Schema Validation"]
    n3 --> n4
    n5["Explicit Error Handling, Enums, and Pattern Checks"]
    n4 --> n5
    n6["Bounded Memory, Ring Buffer, and MVCC Board"]
    n5 --> n6
    n7["Bounded Parallel Loops with cap"]
    n6 --> n7
    n8["Lazy Generators and Pull-Based Pipelines"]
    n7 --> n8
    n9["Physical Unit Algebra"]
    n8 --> n9
    n10["Formal Invariants and Verified Clamping"]
    n9 --> n10
    n11["HTTP Route Decorators, SSE, and Streams"]
    n10 --> n11
```

## Chapters

- [Hello World and First Function](01-hello-and-install.md).
- [Bindings, Functions, and Checked Math](02-bindings-and-math.md).
- [Raw Backticks, Multiline Text, and Streamable Text](03-strings-and-text.md).
- [Core Types, Unified Slices, and Nested Destructuring](04-slices-and-destructuring.md).
- [One-Pass CSV Schema Validation](05-schemas-and-validation.md).
- [Explicit Error Handling, Enums, and Pattern Checks](06-errors-enums-and-is.md).
- [Bounded Memory, Ring Buffer, and MVCC Board](07-memory-ring-and-board.md).
- [Bounded Parallel Loops with cap](08-cap-concurrency.md).
- [Lazy Generators and Pull-Based Pipelines](09-streams-and-pipelines.md).
- [Physical Unit Algebra](10-physical-units.md).
- [Formal Invariants and Verified Clamping](11-proofs-and-targets.md).
- [HTTP Route Decorators, SSE, and Streams](12-http-services.md).
