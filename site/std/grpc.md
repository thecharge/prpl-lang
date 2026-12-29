# `std/grpc`

Length-prefixed gRPC message framing encoder and decoder.

## When to use

Use `std/grpc` to frame and unframe gRPC payloads over HTTP/2 transports.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `encode_frame` | `grpc.encode_frame(payload_hex: text, compressed: bool): text or ValidationError` | Encode a 5-byte gRPC HTTP/2 Length-Prefixed-Message frame. |
| `decode_frame` | `grpc.decode_frame(frame_hex: text): record or ValidationError` | Decode a gRPC Length-Prefixed-Message frame into { compressed, length, payload_hex }. |

## Errors, faults, and complexity

- **Errors and faults:** Truncated headers or invalid hex frames return `ValidationError`.
- **Complexity:** Encoding and decoding run in `O(n)` over payload bytes.

## Runnable example

```prpl
use `std/grpc`
let frame = grpc.encode_frame(`6869`, false) or exit `grpc encode failed`
let dec = grpc.decode_frame(frame) or exit `grpc decode failed`
assert(!dec.compressed && dec.payload_hex == `6869`, `gRPC frame round-trips`)
print(dec.payload_hex)
```

Back to [Standard Library Index](index.md).
