## ADDED Requirements

### Requirement: Real outbound HTTP/1.1 and HTTPS/TLS client in `std/http`
The `std/http` module SHALL replace synthetic `200 ok` stubs (`Gap 09`) with live outbound `http.get`, `http.post`, `http.put`, `http.delete`, and `http.request` over both plain TCP (`http://`) and TLS 1.2/1.3 (`https://`) with certificate verification, configurable timeouts, body size caps, custom headers, cancellation, and redirect limits across both `prpl-vm` and native C11 binaries. Exported types `HttpError` and `Response` SHALL compile cleanly in native C11 (`Gap 26`).

#### Scenario: Live outbound HTTP POST reaches a recording loopback server (`B15b`)
- **WHEN** a PRPL program with `[capabilities] net = true` calls `http.post("http://127.0.0.1:<port>/echo", body)` or `http.request({ method: "POST", url: ..., headers: ..., body: ..., timeout_ms: 5000, max_redirects: 5 })`
- **THEN** the independent loopback recording server observes the actual request method, headers, and payload, and both `prpl run --vm` and native C11 `prpl run` return `{ status, headers, body, url }` matching byte-for-byte with zero synthetic fallback.

#### Scenario: TLS certificate verification, timeout, and redirect rejection (`B15b`)
- **WHEN** a program calls `http.get("https://...")` against an untrusted/mismatched TLS certificate, an unreachable host, or a stalled endpoint past `timeout_ms`
- **THEN** the runtime MUST reject the handshake or abort cleanly and return `HttpError` without leaking partial plaintext or fabricating a `200` response.

#### Scenario: Unit-test isolation and reconciled `E016` taint preservation (`Gap 09`, `B15b`)
- **WHEN** a `@unit` test calls `http.get` or `http.post` without registering `testing.mock(url, ...)`
- **THEN** the runner SHALL fail with `E043` / `F007` (preserving unit-test isolation), and response bodies returned by `std/http` SHALL remain taint-tracked as untrusted external `Data` enforced by diagnostic **`E016`** (never colliding with coverage code `E040`).

### Requirement: Optional TLS termination and concurrency in `http.serve`
The `http.serve` API SHALL expose one consistent TLS configuration contract: file-path form `http.serve_tls(addr, { cert_path, key_path, max_body_bytes?, timeout_ms? }, handler, max_requests?)` and explicit inline PEM form `{ cert_pem, key_pem }` (`Gap 09`), supporting HTTPS/1.1 persistent connections and concurrent clients (1 to 32 connections, bodies 0 to 1 MiB) in native C11 and VM builds while failing explicitly on `wasm32` and `no_std` embedded targets.

#### Scenario: Live HTTPS loopback server handles concurrent clients and malformed traffic (`B15a`)
- **WHEN** `http.serve_tls` runs on `127.0.0.1:<port>` with a test CA certificate and independent clients issue concurrent requests, canceled connections, and malformed HTTP traffic
- **THEN** valid clients complete TLS 1.2/1.3 handshakes and receive exact expected responses, malformed or canceled connections never wedge subsequent requests, and zero sockets or memory leak under ASan/LSan.

### Requirement: Alpha.3 fixed loopback benchmark
The native Linux backend SHALL expose `http.serve_fixed(int, text, text)` for a fixed bodyless GET route on loopback with two workers.
The example SHALL allow only canonical port arguments from 1024 through 65535 and run an offline preview without arguments.

#### Scenario: Malformed traffic stays isolated
- **WHEN** the server receives valid pipelined hits and misses, ambiguous request framing, then a valid request on a fresh connection
- **THEN** it preserves reply order, rejects the invalid frame with 400 and closes that connection, and serves the fresh request

#### Scenario: Check the proof boundaries
- **WHEN** a verifier changes the port lower bound, a status code or the payload identity assertion
- **THEN** PRPL reports counterexamples, and the original example discharges three nonempty obligations
- **AND** bounded C checks cover partial sends and exact routing for a fixed request frame with four arbitrary suffix bytes, including malformed inputs

### Requirement: Bounded HTTP input and typed JSON ingestion
HTTP servers SHALL accept a configured maximum body size and respect every enclosing memory limit.
Both engines SHALL reject ambiguous lengths, oversized bodies and truncated documents before dispatch.
Streaming handlers SHALL consume bounded chunks without assembling a contiguous raw JSON body.
The default chunk size SHALL come from memory.stream_chunk_bytes, initially 262144 bytes.

#### Scenario: Oversized and split vector requests
- **WHEN** a client sends a 1,024 by 1,536 batch across arbitrary packet boundaries
- **THEN** validate every dimension and payload before committing the batch.
- **AND** reject requests exceeding the declared budget without dispatch or partial state changes.
- **AND** measure peak memory and verify recovery with the next valid request.

#### Scenario: Preserve the requested route
- **WHEN** a request line contains an invalid version, spaces inside the target or excessive lengths
- **THEN** both engines reject it before dispatch and preserve the next valid request.
- **AND** neither engine silently shortens a method or a target.
