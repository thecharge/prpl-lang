# OpenTelemetry Observability Guide

PRPL includes first-class OpenTelemetry tracing with zero external SDK dependencies.
Add `@span` to any function and run with `--otel` to capture structured OTLP JSON traces.

## Instrumenting Functions with `@span`

Attach `@span("name")` to functions or stages you want to measure.
PRPL records start time, duration, attributes, peak memory, and parent-child span links automatically.

```prpl
@span("parse_batch")
fn count_items(xs: int[]): int {
    return xs.len
}

let n = count_items([10, 20, 30])
print("counted={n}")
```

## Exporting OTLP JSON Traces

Run any PRPL program with `--otel` to export OpenTelemetry spans.

```bash
# Write OTLP JSON trace output to a file
prpl run --otel ./trace.json examples/15_otel_observability.prpl

# Or export through the standard OTLP environment variable
OTEL_EXPORTER_OTLP_ENDPOINT=file://./trace.json prpl run examples/15_otel_observability.prpl
```

## Distributed `traceparent` Propagation

When a program calls a remote `@stage` across containers or nodes, PRPL propagates W3C `traceparent` headers automatically.
All worker spans share one unified `trace_id` and link back to their coordinator parent span.

```mermaid
sequenceDiagram
    participant Coord as Coordinator Container
    participant W1 as Worker Container 1 (Chunks 0..N/2)
    participant W2 as Worker Container 2 (Chunks N/2..N)
    Coord->>W1: traceparent + byte range [0..512 MB]
    Coord->>W2: traceparent + byte range [512..1024 MB]
    W1-->>Coord: partial aggregate + OTLP spans
    W2-->>Coord: partial aggregate + OTLP spans
    Coord->>Coord: merge results under unified trace_id
```

Explore real captured traces from the 1.00 GiB streaming JSON benchmark on the [Interactive Benchmark & OTel Explorer](../../site/benchmarks.html).
