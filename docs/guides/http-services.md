# HTTP Services and Production APIs Guide

Build fast HTTP APIs in PRPL with native types, decorators, and built-in telemetry.
Every route compiles into a static radix router with automatic OpenTelemetry spans.
Native Linux builds handle persistent connections with `epoll` and support TLS 1.2/1.3.

## Request Lifecycle

Each request passes through middleware, route matching, schema validation, and your handler.

```mermaid
flowchart LR
    Client["HTTP / TLS Client"] --> Epoll["Native epoll Worker"]
    Epoll --> Mw["@middleware Chain"]
    Mw --> Router["Static Radix Router"]
    Router --> Val["@validate Schema"]
    Val --> Handler["Route Handler"]
    Handler --> Obs["JSON Logs + OTel Spans"]
```

## 1. Define Native Request and Response Types

Use bounded types to reject bad values at the API edge.
PRPL checks bounds like `text(1, 120)` and `int(1, 5)` at compile time and runtime.

```prpl
type TaskId = int(1, 1000000)
type Priority = int(1, 5)
type TaskTitle = text(1, 120)

type CreateTaskInput = {
    title: TaskTitle,
    priority: Priority,
}

type Task = {
    id: TaskId,
    title: TaskTitle,
    done: bool,
    priority: Priority,
}

type ApiError = {
    code: text,
    message: text,
}
```

## 2. Declare Grouped Routes and Handlers

Use decorators to map HTTP methods and paths directly to functions.
Call `http.app()` to build the compiled dispatcher function.

| Decorator | Purpose |
| :--- | :--- |
| `` @group(`/api/v1`) `` | Add a shared path prefix to routes or middleware. |
| `` @get(`/tasks/:id`) `` | Match `GET` requests and extract `req.params.id`. |
| `` @post(`/tasks`) `` | Match `POST` requests. |
| `` @put(`/tasks/:id`) `` | Match `PUT` requests. |
| `` @delete(`/tasks/:id`) `` | Match `DELETE` requests. |
| `` @patch(`/tasks/:id`) `` | Match `PATCH` requests. |
| `` @sse(`/events`) `` | Return a `text/event-stream` response with `http.sse(...)`. |
| `` @stream(`/chunks`) `` | Return a chunked stream with `http.stream(...)`. |

```prpl
use `std/http`

@group(`/api/v1`)
@get(`/tasks/:id`)
fn get_task(req: record): record {
    return http.json(200, { id: req.params.id })
}

@sse(`/events`)
fn events(req: record): record {
    return http.sse([{ event: `ping`, data: `ok` }])
}
```

## 3. Validate Requests with `@validate`

Attach `@validate(BodyType)` above a route decorator.
PRPL parses `req.body` and checks it against `BodyType` before your handler runs.
Invalid payloads return `400 Bad Request` automatically.

```prpl
@group(`/api/v1`)
@validate(CreateTaskInput)
@post(`/tasks`)
fn create_task(req: record): record {
    let input = req.body
    return http.json(201, { title: input.title, priority: input.priority })
}
```

You can also validate route parameters with `@validate(BodyType, ParamsType)`.

## 4. Add Middleware for Auth and Logging

Mark shared hooks with `@middleware`.
Return `{}` or `null` to continue to the next step.
Return a response to stop the request early, such as `401 Unauthorized`.

```prpl
use `std/http`
use `std/log`

@middleware
fn log_request(req: record): record {
    log.info(`http.request`, { method: req.method, path: req.path })
    return {}
}

@group(`/api/v1`)
@middleware
fn require_auth(req: record): record {
    let auth = req.headers.get(`authorization`, ``)
    if auth != `Bearer secret123` {
        return http.json(401, { code: `UNAUTHORIZED`, message: `missing token` })
    }
    return {}
}
```

## 5. Handle Errors Explicitly

PRPL has no hidden exceptions.
Use `or` to recover with a default or return an error response right away.

```prpl
fn api_error(status: int, code: text, message: text): record {
    log.warn(`http.error`, { status: status, code: code, message: message })
    return http.json(status, { code: code, message: message })
}

@group(`/api/v1`)
@get(`/tasks/:id`)
fn read_task(req: record): record {
    let id = req.params.id as int or return api_error(400, `BAD_ID`, `id must be an integer`)
    return http.json(200, { id: id })
}
```

## 6. Observe Logs, Traces, and Metrics

PRPL links structured logs and OpenTelemetry traces automatically.

- **Logs:** `log.info`, `log.warn`, and `log.error` write JSON lines to `stderr`.
- **Correlation:** Every log line includes the active `trace_id` and `span_id`.
- **Traces:** Every `@middleware` and route gets an automatic `@span` name.
- **Metrics:** Expose a `GET /metrics` route with `mem.used()`, `mem.peak()`, and `mem.rss()`.

Set `PRPL_OTEL_MODE=stream` to print OTel spans as JSON lines on `stderr`.
Set `PRPL_OTEL_MODE=file` and `PRPL_OTEL_OUT=./trace.jsonl` to save spans to disk.

## 7. Build, Test, and Run Locally

Use the `prpl` CLI to verify, test, and compile your service:

```bash
# Check types, bounds, complexity, and security rules
prpl check server.prpl

# Run unit tests in both VM memory backends
prpl test --vm tasks_api_test.prpl

# Compile an optimized native binary
prpl build --optimize server.prpl -o ./tasks_api

# Run with live JSON logs and OTel spans
PRPL_OTEL_MODE=stream ./tasks_api
```

Serve plain HTTP with `http.serve(addr, http.app(), 0)`.
Serve HTTPS with `http.serve_tls(addr, cert_pem, key_pem, http.app(), 0)`.

## Full Reference Example

See `examples/tasks_api/` for a complete API with:

- Bounded native types and `@validate` request checks.
- Bearer token `@middleware` and structured error responses.
- Bounded `Board` and `Ring` LRU cache with pagination.
- Structured JSON logs, OTel spans, `/health`, and `/metrics`.
- Local `./build.sh`, `./run.sh`, and `./test.sh` scripts.
