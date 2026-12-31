# Standard Library Decision Matrix (66 Modules)

This guide helps you pick the right PRPL standard library module for each task.
It complements the auto-generated API examples in [stdlib-reference.md](stdlib-reference.md).
Every module listed below matches `crates/prpl-stdlib/src/effect_modules.rs`.

## Quick "When to Use" Guide

| Goal | Recommended Modules |
| :--- | :--- |
| Parse or emit structured text | `std/json`, `std/csv`, `std/data`, `std/html`, `std/text`, `std/regex`, `std/encoding` |
| Store or transform collections | `std/array`, `std/buf`, `std/bytes`, `std/frame`, `std/graph`, `std/map`, `std/set`, `std/sort`, `std/search` |
| Coordinate concurrent state | `std/board`, `std/once`, `std/pool`, `std/queue`, `std/mem` |
| Call OS, disk, or databases | `std/fs`, `std/path`, `std/os`, `std/db`, `std/time`, `std/log` |
| Build network or RPC services | `std/http`, `std/net`, `std/grpc`, `std/rpc`, `std/quic`, `std/mqtt`, `std/coap` |
| Encrypt, sign, or verify trust | `std/crypto`, `std/pqc`, `std/cert`, `std/iso` |
| Run numeric or scientific math | `std/math`, `std/decimal`, `std/fixed`, `std/linalg`, `std/fft`, `std/stats`, `std/signal`, `std/sparse`, `std/spatial`, `std/integrate`, `std/interpolate`, `std/optimize`, `std/ndimage`, `std/plot` |
| Target MCUs, buses, or GPUs | `std/bits`, `std/ram`, `std/gpu`, `std/ble`, `std/hid`, `std/sdio`, `std/usb`, `std/wifi` |
| Build UI, tokenizers, or tests | `std/ui`, `std/bpe`, `std/compress`, `std/meta`, `std/probe`, `std/testing` |

## 8-Backend Support Legend

- `Y`: Supported with parity verification on that backend.
- `-`: Fails closed at compile time because the target lacks host OS or heap primitives.
- Backends: `vm-tree`, `vm-slab`, `c11-o0`, `c11-o3`, `llvm`, `cranelift`, `wasm`, `embedded-rv32`.

## Complete 66-Module Matrix

| Module | When to Use | Capability | Complexity | `vm-tree` | `vm-slab` | `c11-o0` | `c11-o3` | `llvm` | `cranelift` | `wasm` | `embedded-rv32` |
| :--- | :--- | :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| `std/array` | Dense N-D numeric tensors and SIMD matmul | `None` | `O(n)` to `O(n^3)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/bits` | Bitmasks, popcount, clz, ctz, Bloom filters | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/ble` | BLE advertising packet encode and decode | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/board` | Snapshot-isolated MVCC shared key-value state | `None` | `O(log n)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/bpe` | LLM Byte-Pair Encoding tokenization | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/buf` | Mutable list and text accumulation builders | `None` | `O(1)` amortized | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/bytes` | Raw byte buffers, hex, slicing, CRC-32 | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/cert` | X.509 PEM parsing and chain verification | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/coap` | RFC 7252 CoAP constrained IoT packets | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/compress` | Pure-PRPL deflate, gzip, and zstd codecs | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/crypto` | SHA-256/512, BLAKE3, AES-GCM, Ed25519, JWT | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/csv` | RFC 4180 CSV parsing and serialization | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/data` | Multi-format JSON, YAML, TOML, CSV, TSV codec | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/db` | PostgreSQL SQL queries, COPY, and Redis | `fs:write` | `O(rows)` | Y | Y | Y | Y | Y | Y | - | - |
| `std/decimal` | Exact base-10 currency and decimal math | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/encoding` | Base64, Base64URL, Base32, Hex, Basic Auth | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/fft` | Complex and real Fast Fourier Transforms | `None` | `O(n log n)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/fixed` | Deterministic Q16.16 fixed-point and ReLU-Norm | `None` | `O(1)` / `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/frame` | Columnar DataFrames, joins, groupby, Parquet | `None` | `O(n log n)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/fs` | Async-first filesystem IO, walks, SHA-256 | `fs:read` | `O(bytes)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/gpu` | Portable `@gpu` kernel dispatch and buffers | `gpu` | `O(n)` | Y | Y | Y | Y | Y | Y | - | - |
| `std/graph` | Directed graphs, SCC, bidirectional shortest path | `None` | `O(V + E)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/grpc` | Length-prefixed gRPC wire framing | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/hid` | USB HID report framing and descriptors | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/html` | Context-safe HTML entity escaping | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/http` | HTTP/TLS server, router, OpenAPI, WebSocket, fetch | `net` | `O(bytes)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/integrate` | Adaptive quadrature and ODE solvers | `None` | `O(steps)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/interpolate` | 1D linear and cubic Hermite interpolation | `None` | `O(log n)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/iso` | ISO codes, IBAN, UUID, ULID, CIDR, SemVer | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/json` | Strict RFC 8259 JSON parse and stringify | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/linalg` | Dense solve, det, QR, SVD, Cholesky, eigh | `None` | `O(n^3)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/log` | Structured leveled logging with child scopes | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/map` | Immutable key-value dictionary operations | `None` | `O(log n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/math` | IEEE-754 scalar math, trig, constants, gcd | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/mem` | Scoped `mem.limit` budgets and heap telemetry | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/meta` | Compiler version, license, and lock digest | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/mqtt` | MQTT v3.1.1 CONNECT and PUBLISH codecs | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/ndimage` | 2D Gaussian filtering and connected labels | `None` | `O(w * h)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/net` | Async TCP, UDP, Unix sockets, DNS, TLS | `net` | `O(bytes)` | Y | Y | Y | Y | Y | Y | - | - |
| `std/once` | Write-once lazy initialization cells | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/optimize` | Root finding, minimization, curve fitting | `None` | `O(iters)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/os` | Env vars, CLI args, process exec, stdio | `exec` | `O(1)` | Y | Y | Y | Y | Y | Y | - | - |
| `std/path` | Cross-platform path join, normalize, relative | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/plot` | Declarative 2D charts with SVG/PNG output | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/pool` | Bounded reusable fixed-capacity object pool | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/pqc` | CNSA 2.0 ML-KEM, ML-DSA, SLH-DSA, LMS | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/probe` | Deterministic step and allocation counters | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/queue` | Fixed-capacity `Ring<T>` circular buffers | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/quic` | RFC 9000 QUIC varint and header codecs | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/ram` | Alignment, static slab layout, DMA checksums | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/regex` | Linear-time NFA regex match and replace | `fs:read` | `O(n * m)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/rpc` | Binary RPC framing and W3C `traceparent` | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/sdio` | SDIO command frames with CRC-7 and CRC-16 | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/search` | Binary, Eytzinger, MinHeap, TopK search | `None` | `O(log n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/set` | Immutable mathematical sets and set algebra | `None` | `O(log n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/signal` | 1D convolution, IIR filters, peak finding | `None` | `O(n log n)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/sort` | Parallel radix sort, argsort, nth, topk | `None` | `O(n log n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/sparse` | CSR sparse matrices, matvec, Conjugate Gradient | `None` | `O(nnz)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/spatial` | Pairwise `cdist` and KD-tree nearest search | `None` | `O(n log n)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/stats` | Welford stats, Mahalanobis, regression, tests | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/testing` | Snapshots, temp dirs, subprocesses, mocks | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | - |
| `std/text` | UTF-8 case folding, splitting, URL encode | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/time` | RFC 3339 timestamps, time zones, sleep | `None` | `O(1)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/ui` | W3C DTCG design tokens and ANSI styling | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/usb` | USB control setup packets with CRC-5/16 | `None` | `O(n)` | Y | Y | Y | Y | Y | Y | Y | Y |
| `std/wifi` | IEEE 802.11 SSID checks and WPA2 PMK | `None` | `O(iters)` | Y | Y | Y | Y | Y | Y | Y | Y |
