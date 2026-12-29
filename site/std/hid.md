# `std/hid`

USB Human Interface Device (HID) report framing, descriptor parsing, and XOR checksums.

## When to use

Use `std/hid` for keyboards, sensors, and custom USB HID telemetry reports.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `encode_report` | `hid.encode_report(report_id: int, payload_hex: text): text or ValidationError` | Encode a deterministic HID report frame with report ID and XOR checksum. |
| `decode_report` | `hid.decode_report(frame_hex: text): record or ValidationError` | Decode and verify a HID report frame into { report_id, payload_hex, checksum, valid }. |
| `parse_descriptor` | `hid.parse_descriptor(desc_hex: text): record or ValidationError` | Parse a USB HID report descriptor into usage page, usage, report size, count, and item count. |
| `checksum` | `hid.checksum(frame_hex: text): int or ValidationError` | Compute the XOR checksum byte over hex-encoded HID bytes. |

## Errors, faults, and complexity

- **Errors and faults:** Invalid hex payloads or checksum mismatches return `ValidationError`.
- **Complexity:** All HID frame operations run in `O(n)` over report length.

## Runnable example

```prpl
use `std/hid`
let frame = hid.encode_report(1, `0a0b`) or exit `hid encode failed`
let dec = hid.decode_report(frame) or exit `hid decode failed`
assert(dec.report_id == 1 && dec.valid, `HID report verifies checksum`)
print(dec.report_id, dec.valid)
```

Back to [Standard Library Index](index.md).
