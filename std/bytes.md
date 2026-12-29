# `std/bytes`

UTF-8 byte buffers, hex conversion, slicing, equality, and IEEE CRC-32 checksums.

## When to use

Use `std/bytes` for binary framing, checksums, and raw UTF-8 inspection.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `from_text` | `bytes.from_text(s: text): int[]` | Convert UTF-8 text into a list of byte values (`0..255`). |
| `to_text` | `bytes.to_text(bs: int[]): text` | Decode a list of byte values into UTF-8 text. |
| `to_hex` | `bytes.to_hex(bs: int[]): text` | Encode a byte list as lowercase hexadecimal text. |
| `from_hex` | `bytes.from_hex(hex: text): int[] or ValidationError` | Decode a hexadecimal string into a byte list. |
| `len` | `bytes.len(bs: int[]): int` | Return the byte count. |
| `slice` | `bytes.slice(bs: int[], start: int, end: int): int[]` | Return a clamped byte subslice `[start, end)`. |
| `concat` | `bytes.concat(a: int[], b: int[]): int[]` | Concatenate two byte lists. |
| `eq` | `bytes.eq(a: int[], b: int[]): bool` | Return `true` when two byte lists have identical lengths and bytes. |
| `crc32` | `bytes.crc32(bs: int[]): int` | Compute the IEEE 802.3 CRC-32 checksum over a byte list. |
| `char_code` | `bytes.char_code(s: text): int` | Return the Unicode scalar code point of the first character, or `-1` if empty. |
| `from_char_code` | `bytes.from_char_code(cp: int): text` | Encode a Unicode scalar code point to single-character UTF-8 text. |

## Errors, faults, and complexity

- **Errors and faults:** Invalid hex strings or UTF-8 sequences return `ValidationError`.
- **Complexity:** Slicing, hex conversion, and CRC-32 run in `O(n)` time.

## Runnable example

```prpl
use `std/bytes`
let raw = bytes.from_text(`123456789`)
let hex = bytes.to_hex(raw)
let back = bytes.from_hex(hex) or []
assert(bytes.crc32(raw) == 3421780262 && bytes.eq(raw, back), `CRC-32 and hex match`)
print(bytes.crc32(raw))
```

Back to [Standard Library Index](index.md).
