# Specification: Whole Program Tree Shaking And Codegen

## Purpose

Define the whole program tree shaking and codegen requirements for PRPL.

## Requirements

### Requirement: Whole-program reachability tree-shaking and pure-CLI runtime decoupling
The compiler SHALL perform reachability-based whole-program tree-shaking at function, type, and runtime-helper granularity across PIR, C11, LLVM, and WASM, emitting only reachable code and runtime slices and completely decoupling HTTP/DB runtime headers from non-HTTP/non-DB binaries.

#### Scenario: Pure CLI cross-build excludes HTTP runtime and compiles cleanly for macOS AArch64
- **WHEN** `prpl build` compiles a pure CLI program (such as `prpl-grep` or `hello.prpl`) for `linux-x86_64` and `macos-aarch64`
- **THEN** the emitted C11 translation unit contains zero HTTP/TLS/DB headers or symbols, links with `-ffunction-sections -fdata-sections -Wl,--gc-sections`, and succeeds without `strncasecmp` or 0-byte output errors

### Requirement: Runtime slice caching, WASM memory reuse, and C11 regex caching
The compiler and backends SHALL cache precompiled C11 runtime slices by feature signature, reuse freed arena memory in WASM builds, and cache compiled constant regular expressions in C11.

#### Scenario: WASM edge workload sustains flat RSS across 100 requests
- **WHEN** a WASM module executes 100 consecutive requests with arena resets
- **THEN** freed arena memory is reused on rewind so linear memory growth remains flat after warmup
