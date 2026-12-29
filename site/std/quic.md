# `std/quic`

RFC 9000 QUIC variable-length integer codec and Initial packet header encoder.

## When to use

Use `std/quic` for QUIC/HTTP3 framing and varint wire encoding.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `encode_varint` | `quic.encode_varint(n: int): text or ValidationError` | Encode an RFC 9000 QUIC variable-length integer (0..2^62-1) as lowercase hex. |
| `decode_varint` | `quic.decode_varint(hex: text): record or ValidationError` | Decode an RFC 9000 QUIC variable-length integer into { value, bytes_read }. |
| `encode_initial_header` | `quic.encode_initial_header(version: int, dcid_hex: text, scid_hex: text): text or ValidationError` | Encode an RFC 9000 QUIC Initial long-header prefix. |

## Errors, faults, and complexity

- **Errors and faults:** Out-of-range integers or truncated hex inputs return `ValidationError`.
- **Complexity:** Varint encoding and decoding run in `O(1)` time.

## Runnable example

```prpl
use `std/quic`
let enc = quic.encode_varint(15293) or exit `varint encode failed`
let dec = quic.decode_varint(enc) or exit `varint decode failed`
assert(dec.value == 15293, `QUIC varint round-trips`)
print(dec.value)
```

Back to [Standard Library Index](index.md).
