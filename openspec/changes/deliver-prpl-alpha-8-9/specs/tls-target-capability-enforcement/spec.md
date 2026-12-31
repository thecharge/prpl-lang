## ADDED Requirements

### Requirement: Fail-closed compile-time TLS target capability enforcement
The compiler SHALL statically detect TLS usage (`http.serve_tls`, `net.tls_*`, `https://` URLs, and `db.*` `sslmode=require|verify-ca|verify-full`) and MUST fail the build with an explicit diagnostic if the selected target lacks a real TLS provider; it SHALL NEVER silently fall back to plaintext or per-connection `openssl s_server -naccept 1`.

#### Scenario: Static-musl build without static TLS rejects TLS program at compile time
- **WHEN** a program calling `http.serve_tls` or `net.tls_connect` is compiled for `x86_64-linux-musl` without a static TLS provider enabled
- **THEN** `prpl build` exits non-zero with a clear diagnostic naming the target, libc, and supported TLS options

### Requirement: Static TLS linking and machine-readable target capability receipt
The compiler SHALL support static TLS linking for static-musl targets (`--tls=static-openssl` / `--tls=static-mbedtls`), dynamic `*-linux-gnu` targets, and SHALL emit a machine-readable target capability receipt recording `target`, `linker`, `libc`, `pie`, `tls_provider`, and `tls_capabilities`.

#### Scenario: Static-musl binary with static TLS succeeds with empty PATH
- **WHEN** a TLS server and client compiled with static TLS run with `PATH=""` (no external `/usr/bin/openssl`)
- **THEN** the TLS handshake succeeds end-to-end and the emitted capability receipt reports `tls_provider` as static and all TLS capabilities as `true`
