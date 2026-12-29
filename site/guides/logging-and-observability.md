# Find the request behind a log entry

Follow [Serve a typed HTTP request](http-services.md) first.
The compiled server writes both structured logs and timed spans to `search.jsonl` through standard error.
A log tells you what the handler accepted. A span tells you how long the handler ran.

## Find the two accepted searches

The handler records only the validated page size.

```prpl local
let _ = log.info(`search.accepted`, { limit: limit })
```

Read the file with a text editor or use `jq` from the directory where you started the server.

```sh
jq -c 'select(.msg == "search.accepted") | [.msg,.limit]' search.jsonl
```

The five requests produce two matching log entries.

```text
["search.accepted",2]
["search.accepted",10]
```

The duplicate page size returns before the log call. The two POST requests use a different handler.
The VM writes these application logs to standard output. The example uses the standalone binary for request tracing.

## Match a log to its span

```sh
jq -c 'select(.msg == "search.accepted" or .name == "http.GET /search") | [.trace_id,.span_id,.duration_ns]' search.jsonl
```

Look for the same `trace_id` and `span_id` on a log and a timed record.
The log has no duration, so the last column shows `null`. The handler span reports nanoseconds.
The second accepted search has its own trace ID. Look at [parent spans](observability-otel.md) to follow nested calls.

## Follow an upstream call

The native gateway in `examples/gateway/server.prpl` names its calls `gateway.failover` and `gateway.forward`.
With tracing enabled, a valid version 00 `traceparent` supplies the trace and parent IDs.
Malformed or repeated headers start a fresh trace. Each forwarded lookup carries the active span as its parent.
The separate `x-request-id` identifies the lookup for the application.

Keep request bodies, authorization values and cookies out of log fields.
The gateway benchmark tests a synthetic private value and verifies its absence from captured traces.
The test covers the example's selected fields. Review your own application fields before sharing a capture.

The local JSON lines are useful without a collector.
For a separate ingestion example, inspect `examples/observability_otlp` and its fixtures.
