# `std/coap`

Deterministic RFC 7252 CoAP packet encoder and decoder for constrained devices.

## When to use

Use `std/coap` for lightweight UDP IoT telemetry and actuator packets.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `encode_packet` | `coap.encode_packet(msg_type: int, code: int, msg_id: int, path: text, payload: text): text or ValidationError` | Encode an RFC 7252 CoAP packet with delta-encoded Uri-Path options and 0xFF payload marker. |
| `decode_packet` | `coap.decode_packet(frame_hex: text): record or ValidationError` | Decode an RFC 7252 CoAP packet into { msg_type, code, msg_id, path, payload }. |

## Errors, faults, and complexity

- **Errors and faults:** Malformed packet hex or invalid message codes return `ValidationError`.
- **Complexity:** Encoding and decoding run in `O(n)` over packet bytes.

## Runnable example

```prpl
use `std/coap`
let pkt = coap.encode_packet(0, 1, 42, `temp`, `22C`) or exit `coap encode failed`
let dec = coap.decode_packet(pkt) or exit `coap decode failed`
assert(dec.msg_id == 42 && dec.payload == `22C`, `CoAP packet round-trips`)
print(dec.msg_id, dec.payload)
```

Back to [Standard Library Index](index.md).
