## ADDED Requirements

### Requirement: Stateless HTTP handlers execute concurrently without global write-lock serialization
The C11 HTTP runtime SHALL execute handlers that do not mutate shared in-process `board` state under shared `rdlock` with non-blocking fiber yielding across external I/O, and SHALL enforce FIFO ticket fairness for stateful write-locked handlers.

#### Scenario: Concurrent external-DB HTTP writes complete with zero timeouts
- **WHEN** an `http.serve` server backed by PostgreSQL receives 800 writes at concurrency 8, 1,000 writes at concurrency 32, and 1,000 writes at concurrency 64 with 5–15 ms simulated WAL fsync latency on GCC/glibc or Zig/static-musl
- **THEN** all requests succeed with 0 timeouts, 0 prematurely dropped readable connections, active DB writers bounded to `<= 4`, and pooled connections bounded to `<= 16`

### Requirement: Fair monotonic PostgreSQL pool admission and dirty-socket rejection
The C11 database runtime SHALL use a FIFO ticket queue with `CLOCK_MONOTONIC` condition-variable deadlines in `prpl_pg_pool_reserve`, align admission timeout below the HTTP idle timeout, and reject idle pooled sockets that contain unread server bytes.

#### Scenario: Dirty idle connection is discarded before reuse
- **WHEN** a pooled PostgreSQL socket has pending unsolicited bytes (`recv(..., MSG_PEEK | MSG_DONTWAIT) > 0`)
- **THEN** `prpl_pg_conn_alive` returns `false` and the pool replaces the connection before issuing the next query

### Requirement: Live @stream generator responses on POST routes
The HTTP server runtime SHALL allow `@stream` and `@sse` generator handlers on `POST` routes (in addition to `GET`) with live per-yield chunked flushing across both VM and C11 backends.

#### Scenario: POST to @stream generator streams chunks live instead of returning 405
- **WHEN** a client sends an HTTP `POST` request to a `@stream` generator route
- **THEN** the server responds `200 OK` with `Transfer-Encoding: chunked` and flushes each yielded chunk immediately without returning `405 Method Not Allowed`
