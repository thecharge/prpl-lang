# Structured Logging and Observability (OTel)

PRPL provides built-in structured JSON logging, automatic OpenTelemetry (OTel) spans, and native OTLP telemetry.

## 1. Structured JSON Logging

PRPL HTTP servers emit structured newline-delimited JSON logs (`level`, `time`, `msg`, `trace_id`).
For application logs, format structured records with `std/json` and `std/time`:

```prpl
use `std/json`
use `std/time`

fn log_event(level: text, msg: text, req_id: text) {
    let entry = {
        ts_ms: time.utc_now_ms(),
        level: level,
        msg: msg,
        request_id: req_id,
    }
    print(json.format(entry))
}
```

## 2. Automatic OpenTelemetry Spans (`@span`)

Attach `` @span(`name`) `` to any function or HTTP handler:

```prpl
@span(`orders.create`)
@post(`/orders`)
fn create_order(req: record): record {
    return http.json(201, { ok: true })
}
```

Enable OTel export in `pkg.toml` or via environment variables:

```toml
[otel]
mode = "json"
```

Every completed span records:
- `trace_id`, `span_id`, and `parent_span_id` (W3C `traceparent` compatible)
- `duration_ns`, `rss_bytes`, `rss_peak_bytes`, and `arena_resets`
- JSON-escaped span names and node IDs.

## 3. Request Tracing Across Services (`x-request-id` + `traceparent`)

Forward `x-request-id` (RFC 9562 UUIDv7 via `iso.uuid_v7()`) and `traceparent` on outbound `http.fetch` calls so traces stay connected end to end.
See `examples/opencode_server/provider/lib.prpl` for a full working production example.

## 4. Production OTLP + PromQL Engine (`examples/observability_otlp`)

PRPL ships a full 3-package OTLP + PromQL observability engine running inside a 64 MB memory budget:
- Ingests real wire-format OTLP protobuf metrics (`/v1/metrics`), logs (`/v1/logs`), traces (`/v1/traces`), and Prometheus text lines.
- Evaluates PromQL instant, range, subquery, and `{label="val"}` queries.
- Supports disaster-recovery snapshots and cold-restart recovery.
