# Tasks API Example

This package shows a production HTTP API in PRPL.
It uses native bounded types, Bearer auth, an LRU cache, pagination, and SSE events.
Every route emits structured JSON logs and OpenTelemetry spans.

## Files

- `types.prpl`: Defines bounded types and JSON response records.
- `cache.prpl`: Implements a bounded LRU cache on `Board` and `Ring`.
- `server.prpl`: Declares routes, middleware, validation, logging, and `/metrics`.
- `tasks_api_test.prpl`: Tests all endpoints in both VM memory backends.
- `build.sh`: Checks, tests, and compiles the native binary.
- `run.sh`: Starts the server with JSON logs and OTel spans.
- `test.sh`: Runs unit tests and live `curl` checks.

## Quick Start

Run these commands from `examples/tasks_api/`:

```bash
./build.sh
./run.sh
```

In a second terminal, run the live checks:

```bash
./test.sh
```

## Environment Variables

- `TASKS_LISTEN`: Listen address. Default is `127.0.0.1:8090`.
- `TASKS_API_TOKEN`: Bearer token for `/api/v1/*` routes. Default is `secret123`.
- `TASKS_DATA_FILE`: Path for the JSON snapshot file.
- `PRPL_OTEL_MODE`: Set to `stream` to print OTel spans on `stderr`.
