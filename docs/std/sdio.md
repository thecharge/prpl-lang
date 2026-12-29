# `std/sdio`

SDIO command frame encoder/decoder with CRC-7 command and CRC-16 data checks.

## When to use

Use `std/sdio` for SD card and SDIO peripheral protocol drivers.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `encode_cmd` | `sdio.encode_cmd(cmd_index: int, arg: int): text or ValidationError` | Encode a 48-bit SD/SDIO command frame with start/tx bits, CRC-7, and stop bit. |
| `decode_cmd` | `sdio.decode_cmd(frame_hex: text): record or ValidationError` | Decode and verify a 48-bit SD/SDIO command frame. |
| `crc7` | `sdio.crc7(frame_hex: text): int or ValidationError` | Compute the 7-bit SD/SDIO CRC-7 checksum over hex-encoded bytes. |
| `block_crc16` | `sdio.block_crc16(block_hex: text): int or ValidationError` | Compute the SD/SDIO CRC-16-CCITT checksum over a hex-encoded data block. |

## Errors, faults, and complexity

- **Errors and faults:** Invalid command indices or bad hex frames return `ValidationError`.
- **Complexity:** Command framing runs in `O(1)`. Block CRC-16 runs in `O(n)`.

## Runnable example

```prpl
use `std/sdio`
let cmd = sdio.encode_cmd(17, 0) or exit `sdio encode failed`
let crc = sdio.crc7(cmd) or exit `crc7 failed`
assert(cmd.len == 12 && crc >= 0, `encodes 48-bit SDIO command with CRC-7`)
print(cmd, crc)
```

Back to [Standard Library Index](index.md).
