# Tasks API Example

Run a local task list with bounded types, Bearer authentication, a cache, pagination and server-sent events.
Start with an empty process. The live test creates task 1 and updates it.
The test checks each response status. The VM tests inspect response contents.
The service keeps tasks in memory. An optional snapshot records updates but cannot restore them on restart.

## Files

- `types.prpl`: Defines bounded types and JSON response records.
- `cache.prpl` uses a Board for entries and a Ring to track insertion order.
- `server.prpl`: Declares routes, middleware, validation, logging, and `/metrics`.
- `tasks_api_test.prpl`: Tests all endpoints in both VM memory backends.
- `build.sh`: Checks, tests, and compiles the native binary.
- `run.sh`: Starts the server with JSON logs and OTel spans.
- `test.sh`: Runs unit tests and live `curl` checks.

## Quick Start

Run these commands from `examples/tasks_api/`:

```bash
export TASKS_API_TOKEN="$(openssl rand -hex 16)"
./build.sh
./run.sh
```

In a second terminal, run the live checks with the same token:

```bash
export TASKS_API_TOKEN="<same-token>"
./test.sh
```

## Environment Variables

- `TASKS_LISTEN`: Listen address. Default is `127.0.0.1:8090`.
- `TASKS_API_TOKEN`: Required bearer token for `/api/v1/*` routes. Both `./run.sh` and `./test.sh` fail closed when unset.
- Set `TASKS_DB_PATH` to an unused writable path for JSON snapshots. Leave it empty to disable writes.
- `PRPL_OTEL_MODE`: Set to `stream` to print OTel spans on `stderr`.
