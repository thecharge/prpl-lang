# `std/compress`

Pure-PRPL deflate, inflate, gzip, and gunzip compression for text and byte payloads.

## When to use

Use `std/compress` to shrink HTTP bodies, logs, or archive payloads.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `deflate` | `compress.deflate(data: text): text` | Compress UTF-8 text with raw RFC 1951 DEFLATE and return lowercase hex bytes. |
| `inflate` | `compress.inflate(data_hex: text): text or ValidationError` | Decompress hex-encoded raw RFC 1951 DEFLATE bytes back into UTF-8 text. |
| `gzip` | `compress.gzip(data: text): text` | Compress UTF-8 text with RFC 1952 GZIP framing and return lowercase hex bytes. |
| `gunzip` | `compress.gunzip(data_hex: text): text or ValidationError` | Verify CRC-32/ISIZE and decompress hex-encoded RFC 1952 GZIP bytes into UTF-8 text. |

## Errors, faults, and complexity

- **Errors and faults:** Corrupt or truncated compressed streams return `ValidationError`.
- **Complexity:** Compression and decompression run in `O(n)` time.

## Runnable example

```prpl
use `std/compress`
let payload = `prpl-prpl-prpl-prpl-prpl`
let gz = compress.gzip(payload) or exit `gzip failed`
let raw = compress.gunzip(gz) or exit `gunzip failed`
assert(raw == payload, `gzip round-trips text`)
print(raw)
```

Back to [Standard Library Index](index.md).
