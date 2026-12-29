# `std/usb`

USB control setup packet codec with hardware-exact CRC-5 and CRC-16 checksums.

## When to use

Use `std/usb` for USB device/host descriptors and control transfers.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `encode_setup` | `usb.encode_setup(bm_request_type: int, b_request: int, w_value: int, w_index: int, w_length: int): text or ValidationError` | Encode an 8-byte USB 2.0 Setup Packet in little-endian wire order. |
| `decode_setup` | `usb.decode_setup(frame_hex: text): record or ValidationError` | Decode an 8-byte USB 2.0 Setup Packet into its five header fields. |
| `crc5` | `usb.crc5(value: int): int or ValidationError` | Compute USB 2.0 token CRC-5 over an 11-bit value (0..2047). |
| `crc16` | `usb.crc16(payload_hex: text): int or ValidationError` | Compute USB 2.0 data CRC-16 over hex-encoded payload bytes. |

## Errors, faults, and complexity

- **Errors and faults:** Malformed setup packet hex returns `ValidationError`.
- **Complexity:** Setup framing runs in `O(1)`. CRC-16 runs in `O(n)`.

## Runnable example

```prpl
use `std/usb`
let pkt = usb.encode_setup(128, 6, 256, 0, 18) or exit `usb encode failed`
let dec = usb.decode_setup(pkt) or exit `usb decode failed`
assert(dec.b_request == 6 && dec.w_length == 18, `USB setup packet round-trips`)
print(dec.b_request, dec.w_length)
```

Back to [Standard Library Index](index.md).
