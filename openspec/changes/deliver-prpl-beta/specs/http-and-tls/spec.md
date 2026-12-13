## ADDED Requirements

### Requirement: Real outbound HTTP/1.1 and HTTPS/TLS client in `std/http`
The `std/http` module SHALL implement live outbound `http.get`, `http.post`, `http.put`, `http.delete`, and `http.request` over both plain TCP (`http://`) and TLS 1.2/1.3 (`https://`) with certificate verification, configurable timeouts, custom headers, and redirect limits across both `prpl-vm` and native C11 binaries.

#### Scenario: Live outbound HTTP POST with headers and JSON body
- **WHEN** a PRPL program with `[capabilities] net = true` calls `http.post("http://127.0.0.1:<port>/echo", body)` or `http.request({ method: "POST", url: ..., headers: ..., body: ..., timeout_ms: 5000 })`
- **THEN** both `prpl run --vm` and native C11 `prpl run` send a valid HTTP/1.1 request over TCP and return `{ status, headers, body, url }` matching byte-for-byte.

#### Scenario: TLS certificate verification on HTTPS requests
- **WHEN** a program calls `http.get("https://...")` against a server with an untrusted or mismatched TLS certificate
- **THEN** the runtime MUST reject the handshake and return `HttpError` without leaking partial plaintext or bypassing verification by default.

#### Scenario: Unit-test isolation and taint preservation
- **WHEN** a `@unit` test calls `http.get` or `http.post` without registering `testing.mock(url, ...)`
- **THEN** the runner SHALL still fail with `E043` / `F007`, and response bodies returned by `std/http` SHALL remain taint-tracked as untrusted external `Data` (`E040`).

### Requirement: Optional TLS termination in `http.serve`
The `http.serve` API SHALL accept an optional TLS configuration `{ cert_pem, key_pem }` (or `http.serve_tls(addr, cert_path, key_path, handler, max_requests?)`) supporting HTTPS/1.1 serving in native C11 and VM builds while continuing to fail cleanly on `wasm32` and `no_std` embedded targets.

#### Scenario: Live HTTPS loopback server serves encrypted request
- **WHEN** a program starts `http.serve_tls("127.0.0.1:<port>", cert_pem, key_pem, handler, 1)` and a TLS client connects trusting the test CA
- **THEN** the server completes a TLS 1.2/1.3 handshake, invokes `handler(req)`, and returns the encrypted HTTP/1.1 response with exit code `0`.
