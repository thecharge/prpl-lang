# PRPL Standard Library (`docs/std/`)

PRPL ships 65 standard library modules with zero external runtime dependencies.
Import any module with ``use `std/<name>` `` before calling its functions.

## When to use which module

| Domain | Modules |
| :--- | :--- |
| **Data & Codecs** | [`std/bpe`](bpe.md), [`std/bytes`](bytes.md), [`std/compress`](compress.md), [`std/csv`](csv.md), [`std/data`](data.md), [`std/encoding`](encoding.md), [`std/frame`](frame.md), [`std/html`](html.md), [`std/iso`](iso.md), [`std/json`](json.md), [`std/regex`](regex.md), [`std/text`](text.md) |
| **Collections & Sync** | [`std/array`](array.md), [`std/board`](board.md), [`std/buf`](buf.md), [`std/graph`](graph.md), [`std/map`](map.md), [`std/once`](once.md), [`std/pool`](pool.md), [`std/queue`](queue.md), [`std/search`](search.md), [`std/set`](set.md), [`std/sort`](sort.md) |
| **System & I/O** | [`std/db`](db.md), [`std/fs`](fs.md), [`std/mem`](mem.md), [`std/os`](os.md), [`std/path`](path.md), [`std/time`](time.md) |
| **Networking & Wire Protocols** | [`std/coap`](coap.md), [`std/grpc`](grpc.md), [`std/http`](http.md), [`std/mqtt`](mqtt.md), [`std/net`](net.md), [`std/quic`](quic.md), [`std/rpc`](rpc.md) |
| **Crypto & Security** | [`std/cert`](cert.md), [`std/crypto`](crypto.md), [`std/pqc`](pqc.md) |
| **Math & Scientific** | [`std/decimal`](decimal.md), [`std/fft`](fft.md), [`std/integrate`](integrate.md), [`std/interpolate`](interpolate.md), [`std/linalg`](linalg.md), [`std/math`](math.md), [`std/ndimage`](ndimage.md), [`std/optimize`](optimize.md), [`std/plot`](plot.md), [`std/signal`](signal.md), [`std/sparse`](sparse.md), [`std/spatial`](spatial.md), [`std/stats`](stats.md) |
| **Hardware & Embedded** | [`std/bits`](bits.md), [`std/ble`](ble.md), [`std/gpu`](gpu.md), [`std/hid`](hid.md), [`std/ram`](ram.md), [`std/sdio`](sdio.md), [`std/usb`](usb.md), [`std/wifi`](wifi.md) |
| **UI & Observability** | [`std/log`](log.md), [`std/meta`](meta.md), [`std/probe`](probe.md), [`std/testing`](testing.md), [`std/ui`](ui.md) |

## All 65 standard modules

| Module | Capability | VM | C11 | LLVM | WASM | GPU | Embedded | Summary |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| [`std/array`](array.md) | `None` | Yes | Yes | Yes | Yes | - | - | N-dimensional numeric arrays with vectorized math, views, quantization, and deterministic RNG. |
| [`std/bits`](bits.md) | `None` | Yes | Yes | Yes | Yes | Yes | Yes | Fixed-width bitwise masks, rotations, leading/trailing zero counts, and wrapping arithmetic. |
| [`std/ble`](ble.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Deterministic Bluetooth Low Energy advertising packet encoder and decoder. |
| [`std/board`](board.md) | `None` | Yes | Yes | Yes | Yes | - | - | Snapshot-isolated MVCC key-value board for safe concurrent state sharing. |
| [`std/bpe`](bpe.md) | `None` | Yes | Yes | Yes | Yes | - | - | Byte-Pair Encoding (BPE) tokenizer loader, encoder, and decoder for LLM workflows. |
| [`std/buf`](buf.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Mutable list and text builders that freeze into immutable PRPL values. |
| [`std/bytes`](bytes.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | UTF-8 byte buffers, hex conversion, slicing, equality, and IEEE CRC-32 checksums. |
| [`std/cert`](cert.md) | `None` | Yes | Yes | Yes | Yes | - | - | X.509 PEM certificate parsing, chain verification, CSR signing, and self-signed generation. |
| [`std/coap`](coap.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Deterministic RFC 7252 CoAP packet encoder and decoder for constrained devices. |
| [`std/compress`](compress.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Pure-PRPL deflate, inflate, gzip, and gunzip compression for text and byte payloads. |
| [`std/crypto`](crypto.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | SHA-256/512, BLAKE3, HKDF, AES-256-GCM, ChaCha20-Poly1305, Ed25519, X25519, JWT, and PASETO. |
| [`std/csv`](csv.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | RFC 4180 CSV parser and serializer that pairs directly with typed `as Schema[]` validation. |
| [`std/data`](data.md) | `None` | Yes | Yes | Yes | Yes | - | - | Unified multi-format codec (`json`, `jsonl`, `yaml`, `csv`, `psv`, `tsv`, `toml`) for `Data`. |
| [`std/db`](db.md) | `fs:write` | Yes | Yes | Yes | - | - | - | SQL query, exec, COPY IN, LISTEN/NOTIFY, and Redis client helpers (`fs:write` capability). |
| [`std/decimal`](decimal.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Exact base-10 arithmetic, parsing, comparison, and currency rounding with zero float drift. |
| [`std/encoding`](encoding.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | RFC 4648 Base64, Base64URL, Base32, Hex, and HTTP Basic Auth encoders and decoders. |
| [`std/fft`](fft.md) | `None` | Yes | Yes | Yes | Yes | - | - | Complex and real Fast Fourier Transforms (`fft`, `ifft`, `rfft`, `irfft`). |
| [`std/frame`](frame.md) | `None` | Yes | Yes | Yes | Yes | - | - | Typed columnar DataFrames with null masks, joins, groupby, rolling windows, CSV, and Parquet. |
| [`std/fs`](fs.md) | `fs:read` | Yes | Yes | Yes | Yes | - | - | Filesystem metadata, directory traversal, atomic writes, locks, and SHA-256 hashing. |
| [`std/gpu`](gpu.md) | `gpu` | Yes | Yes | Yes | - | - | - | Portable `@gpu` kernel dispatch across host VM, Vulkan SPIR-V, CUDA PTX, ROCm, and WGSL. |
| [`std/graph`](graph.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | In-memory directed dependency graph with neighbor queries, transitive impact, and packing. |
| [`std/grpc`](grpc.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Length-prefixed gRPC message framing encoder and decoder. |
| [`std/hid`](hid.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | USB Human Interface Device (HID) report framing, descriptor parsing, and XOR checksums. |
| [`std/html`](html.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Context-safe HTML entity escaping to prevent XSS in rendered templates. |
| [`std/http`](http.md) | `net` | Yes | Yes | Yes | Yes | - | - | Typed HTTP server, router, OpenAPI 3.1 generator, TLS, SSE, WebSockets, and `fetch` client. |
| [`std/integrate`](integrate.md) | `None` | Yes | Yes | Yes | Yes | - | - | Adaptive numerical quadrature (`quad`) and initial-value ODE solver (`solve_ivp`). |
| [`std/interpolate`](interpolate.md) | `None` | Yes | Yes | Yes | Yes | - | - | 1D linear and shape-preserving cubic Hermite (`pchip`) interpolation. |
| [`std/iso`](iso.md) | `None` | Yes | Yes | Yes | Yes | - | - | ISO country, currency, IBAN, BIC, UUID, ULID, CIDR, email, URL, and SemVer validators. |
| [`std/json`](json.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Strict RFC 8259 JSON parser, decoder, and serializer. |
| [`std/linalg`](linalg.md) | `None` | Yes | Yes | Yes | Yes | - | - | Dense linear algebra: `solve`, `det`, `norm`, `cholesky`, `qr`, `svd`, `lstsq`, and `eigh`. |
| [`std/log`](log.md) | `None` | Yes | Yes | Yes | Yes | - | - | Structured leveled logging (`debug`, `info`, `warn`, `error`) with child contexts. |
| [`std/map`](map.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Immutable key-value dictionary with pipe-friendly `set`, `get`, `remove`, and `merge`. |
| [`std/math`](math.md) | `None` | Yes | Yes | Yes | Yes | - | - | IEEE 754 binary64 and binary32 scalar math, trigonometry, FMA, and special functions. |
| [`std/mem`](mem.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Zero-GC memory ceiling enforcement (`mem.limit`) and live heap/RSS telemetry. |
| [`std/meta`](meta.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Compile-time compiler version, author, license, git revision, and lockfile digest. |
| [`std/mqtt`](mqtt.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Deterministic MQTT v3.1.1 CONNECT and PUBLISH packet encoder and decoder. |
| [`std/ndimage`](ndimage.md) | `None` | Yes | Yes | Yes | Yes | - | - | 2D image Gaussian filtering and connected-component labeling. |
| [`std/net`](net.md) | `net` | Yes | Yes | Yes | - | - | - | TCP sockets, UDP datagrams, and DNS hostname resolution (`net` capability). |
| [`std/once`](once.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Write-once initialization cells (`new`, `set`, `get`, `get_or`) for lazy singletons. |
| [`std/optimize`](optimize.md) | `None` | Yes | Yes | Yes | Yes | - | - | Scalar root finding (`brentq`), unconstrained minimization, least squares, and curve fitting. |
| [`std/os`](os.md) | `exec` | Yes | Yes | Yes | - | - | - | Environment variables, CLI arguments, process execution, host metadata, and stdio (`exec` capability). |
| [`std/path`](path.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Cross-platform path joining, normalization, extension inspection, and relative resolution. |
| [`std/plot`](plot.md) | `None` | Yes | Yes | Yes | Yes | - | - | Declarative 2D charts (`plot`, `scatter`, `bar`, `hist`, `imshow`) with SVG and PNG export. |
| [`std/pool`](pool.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Bounded reusable object pool (`new`, `acquire`, `release`, `len`, `capacity`). |
| [`std/pqc`](pqc.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | NIST post-quantum cryptography: SHA-3, SHAKE, ML-KEM-768, ML-DSA-65, and SLH-DSA. |
| [`std/probe`](probe.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Deterministic execution step and allocation byte counters for profiling and budgets. |
| [`std/queue`](queue.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Fixed-capacity `Ring<T>` circular buffer that overwrites the oldest item when full. |
| [`std/quic`](quic.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | RFC 9000 QUIC variable-length integer codec and Initial packet header encoder. |
| [`std/ram`](ram.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Power-of-two alignment, static slab pool layout calculation, and DMA checksums. |
| [`std/regex`](regex.md) | `fs:read` | Yes | Yes | Yes | Yes | - | - | Linear-time regular expression matching, replacement, splitting, and file search. |
| [`std/rpc`](rpc.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Binary RPC frame codec and W3C `traceparent` header creation and validation. |
| [`std/sdio`](sdio.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | SDIO command frame encoder/decoder with CRC-7 command and CRC-16 data checks. |
| [`std/search`](search.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Binary, lower/upper bound, interpolation, Eytzinger, and B-tree cache-friendly search. |
| [`std/set`](set.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Immutable mathematical set with `add`, `remove`, `union`, `intersection`, and `difference`. |
| [`std/signal`](signal.md) | `None` | Yes | Yes | Yes | Yes | - | - | 1D convolution, FFT convolution, cross-correlation, SOS IIR filtering, and peak detection. |
| [`std/sort`](sort.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | Parallel radix sort, stable/unstable sorts, `argsort`, `nth` selection, and `topk`. |
| [`std/sparse`](sparse.md) | `None` | Yes | Yes | Yes | Yes | - | - | Compressed Sparse Row (`csr`) matrices, sparse `matvec`, and Conjugate Gradient (`cg`). |
| [`std/spatial`](spatial.md) | `None` | Yes | Yes | Yes | Yes | - | - | Pairwise distance matrices (`cdist`) and KD-tree nearest-neighbor queries (`kdtree`). |
| [`std/stats`](stats.md) | `None` | Yes | Yes | Yes | Yes | - | `mean`, `median`, `variance`, `stddev` | Descriptive statistics, normal CDF, z-scores, Pearson correlation, t-tests, and linear regression. |
| [`std/testing`](testing.md) | `None` | Yes | Yes | Yes | Yes | - | - | Test helpers for golden snapshots, temporary directories, subprocesses, and fault mocks. |
| [`std/text`](text.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | UTF-8 string case folding, trimming, splitting, escaping, URL encoding, and SHA-256. |
| [`std/time`](time.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | RFC 3339 timestamps, calendar dates, time zones, durations, and monotonic clocks. |
| [`std/ui`](ui.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | DTCG design token loading, role resolution, CSS variable emission, and ANSI terminal styling. |
| [`std/usb`](usb.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | USB control setup packet codec with hardware-exact CRC-5 and CRC-16 checksums. |
| [`std/wifi`](wifi.md) | `None` | Yes | Yes | Yes | Yes | - | Yes | IEEE 802.11 SSID validation and WPA2 PBKDF2-SHA1 PMK derivation. |

See also the [PRPL Language Guide](../language/index.md), [Embedded and Boards Guide](../guides/embedded-and-boards.md), and [GPU Programming Guide](../guides/gpu-programming.md).
