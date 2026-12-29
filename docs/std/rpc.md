# `std/rpc`

Binary RPC frame codec and W3C `traceparent` header creation and validation.

## When to use

Use `std/rpc` for distributed service framing and OpenTelemetry trace propagation.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `encode_frame` | `rpc.encode_frame(req_id: int, method: text, traceparent: text, payload_hex: text): text or ValidationError` | Encode a zero-copy PRPC binary frame with W3C traceparent and trailing IEEE CRC-32. |
| `decode_frame` | `rpc.decode_frame(frame_hex: text): record or ValidationError` | Decode and verify a PRPC binary frame into { req_id, flags, method, traceparent, payload_hex, crc32 }. |
| `new_traceparent` | `rpc.new_traceparent(trace_id_hex: text, span_id_hex: text): text or ValidationError` | Construct a canonical W3C Trace Context traceparent header (00-<32hex>-<16hex>-01). |
| `validate_traceparent` | `rpc.validate_traceparent(tp: text): bool` | Validate a W3C Trace Context traceparent header string. |

## Errors, faults, and complexity

- **Errors and faults:** Malformed frames or invalid traceparent headers return `ValidationError`.
- **Complexity:** Framing and trace validation run in `O(n)` time.

## Runnable example

```prpl
use `std/rpc`
let tp = rpc.new_traceparent(`4bf92f3577b34da6a3ce929d0e0e4736`, `00f067aa0ba902b7`) or exit `tp failed`
let valid = rpc.validate_traceparent(tp)
assert(valid, `generated W3C traceparent is valid`)
print(valid)
```

Back to [Standard Library Index](index.md).
