# `std/ble`

Deterministic Bluetooth Low Energy advertising packet encoder and decoder.

## When to use

Use `std/ble` to build and parse BLE advertisement payloads.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `encode_adv` | `ble.encode_adv(name: text, service_uuid_hex: text, flags: int): text or ValidationError` | Encode BLE GAP Advertising Data LTV structures as lowercase hex. |
| `decode_adv` | `ble.decode_adv(frame_hex: text): record or ValidationError` | Decode BLE GAP Advertising Data LTV structures into { name, service_uuid_hex, flags, ad_count }. |

## Errors, faults, and complexity

- **Errors and faults:** Oversized names or malformed hex frames return `ValidationError`.
- **Complexity:** Encoding and decoding run in `O(n)` time over packet bytes.

## Runnable example

```prpl
use `std/ble`
let pkt = ble.encode_adv(`PRPL`, `180f`, 6) or exit `adv encode failed`
let dec = ble.decode_adv(pkt) or exit `adv decode failed`
assert(dec.name == `PRPL`, `round-trip BLE name`)
print(dec.name)
```

Back to [Standard Library Index](index.md).
