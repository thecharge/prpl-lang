# PRPL Language Guide

```mermaid
flowchart LR
    n0["Hello World and First Function"]
    n1["Bindings, Functions, and Checked Math"]
    n0 --> n1
    n2["Unified Backtick Strings and Templating"]
    n1 --> n2
    n3["Lists, Slices, Spreads, and Nested Destructuring"]
    n2 --> n3
    n4["Multi-Type Spreads and Custom Validation Messages"]
    n3 --> n4
    n5["Explicit Errors, Enums, and Enum-Keyed Maps"]
    n4 --> n5
    n6["Bounded Memory, Ring Buffer, and MVCC Board"]
    n5 --> n6
    n7["Bounded Parallel Loops with cap"]
    n6 --> n7
    n8["Lazy JSONL Streaming Pipeline and Safe Recovery"]
    n7 --> n8
    n9["Physical Units and Native Decimal Equations"]
    n8 --> n9
    n10["Formal Invariants and Verified Clamping"]
    n9 --> n10
    n11["HTTP Route Decorators, Health, Validation, and Streams"]
    n10 --> n11
```

## Chapters

- [Hello World and First Function](01-hello-and-install.md).
- [Bindings, Functions, and Checked Math](02-bindings-and-math.md).
- [Unified Backtick Strings and Templating](03-strings-and-text.md).
- [Lists, Slices, Spreads, and Nested Destructuring](04-slices-and-destructuring.md).
- [Multi-Type Spreads and Custom Validation Messages](05-schemas-and-validation.md).
- [Explicit Errors, Enums, and Enum-Keyed Maps](06-errors-enums-and-is.md).
- [Bounded Memory, Ring Buffer, and MVCC Board](07-memory-ring-and-board.md).
- [Bounded Parallel Loops with cap](08-cap-concurrency.md).
- [Lazy JSONL Streaming Pipeline and Safe Recovery](09-streams-and-pipelines.md).
- [Physical Units and Native Decimal Equations](10-physical-units.md).
- [Formal Invariants and Verified Clamping](11-proofs-and-targets.md).
- [HTTP Route Decorators, Health, Validation, and Streams](12-http-services.md).
