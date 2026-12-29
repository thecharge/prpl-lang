# Specification: Cross Platform Async HTTP And DB

## Purpose

Define the cross platform async http and db requirements for PRPL.

## Requirements

### Requirement: High-throughput 2x-10x HTTP router and server hot path
`std/http` SHALL compile routes into a flat, cache-line-aligned compressed radix trie (with perfect-hash dispatch for static routes) using SWAR/SIMD method+path scanning, zero-`MSG_PEEK` `SO_REUSEPORT` ring-buffered I/O, vectored `writev` responses, zero-copy arena slices for headers/params, and graceful `SIGTERM` connection draining—delivering 2x to 10x higher HTTP routing throughput over `v1.0.0-alpha.5` benchmarks.

#### Scenario: HTTP router delivers 2x-10x throughput with zero per-request heap allocations
- **WHEN** the HTTP routing benchmark runs parameterized (`:id`, `*path`) and static routes under concurrent load
- **THEN** routing throughput achieves at least 2x–10x the `alpha.5` baseline with flat RSS and verified wire-protocol correctness

### Requirement: Cross-platform native async I/O reactor and native `std/net` sockets
The C11 async runtime (`async_reactor.c`) SHALL provide native non-blocking event-driven I/O across Linux (`epoll`, plus optional `io_uring`), macOS/BSD (`kqueue`), and Windows (`IOCP`), exposing non-blocking TCP, UDP, and Unix domain sockets in `std/net` with native TLS 1.3 (`rustls` in VM, opt-in `mbedTLS 3.x` in C11).

#### Scenario: Native async sockets run across Linux, macOS, and Windows
- **WHEN** an async network client or server opens concurrent TCP/Unix TLS 1.3 sockets on Linux, macOS, or Windows
- **THEN** the runtime dispatches socket readiness via the native OS reactor without blocking thread pools and respects container/cgroup CPU quotas dynamically

### Requirement: Pooled outbound HTTP/1.1 + TLS 1.3 client with unit-test isolation
`std/http` SHALL provide a real pooled outbound HTTP/1.1 + TLS 1.3 ALPN client (`get`, `post`, `put`, `delete`, `request`) enforcing `@unit` mock isolation (`E043`) and `E016` taint tracking.

#### Scenario: Live HTTPS outbound request and unit-test isolation
- **WHEN** a program calls `http.get("https://...")` in production vs inside `@unit`
- **THEN** production performs real TLS 1.3 certificate-verified HTTPS, while `@unit` rejects live network calls with `E043` unless mocked

### Requirement: Native-socket PostgreSQL v3, Redis RESP, and embedded SQLite database drivers
`std/db` SHALL replace synthetic stubs with real native-socket **PostgreSQL v3** extended-query wire protocol (TCP/Unix + TLS + SCRAM-SHA-256 + prepared statements + connection pooling + transactions), **Redis RESP2/RESP3** native-socket client, and **embedded SQLite** (`rusqlite` / conditional C11 `sqlite3.c`), enforcing `[capabilities] db = true` and `E016` taint checks.

#### Scenario: Native-socket PostgreSQL and embedded SQLite transactions with taint enforcement
- **WHEN** a program executes parameterized queries inside a transaction over a native PostgreSQL socket or embedded SQLite, and another program interpolates tainted HTTP input directly into SQL
- **THEN** the parameterized transaction commits and returns typed rows identically in VM and C11, while the tainted SQL string is rejected with `E016`
