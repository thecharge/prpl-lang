# `std/ram`

Power-of-two alignment, static slab pool layout calculation, and DMA checksums.

## When to use

Use `std/ram` to size cache-aligned DMA buffers and bare-metal static pools.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `align_up` | `ram.align_up(size: int, align: int): int or ValidationError` | Round a byte size upward to a power-of-two alignment boundary. |
| `pool_layout` | `ram.pool_layout(block_size: int, count: int, align: int): record or ValidationError` | Compute a DMA-aligned fixed-block pool layout (stride, total_bytes, waste_per_block). |
| `dma_checksum` | `ram.dma_checksum(payload_hex: text): int or ValidationError` | Compute an IEEE CRC-32 integrity checksum over hex-encoded DMA buffer bytes. |

## Errors, faults, and complexity

- **Errors and faults:** Non-power-of-two alignments or invalid hex payloads return `ValidationError`.
- **Complexity:** Alignment and layout math run in `O(1)`. Checksums run in `O(n)`.

## Runnable example

```prpl
use `std/ram`
let aligned = ram.align_up(500, 32) or exit `align failed`
let csum = ram.dma_checksum(`0a141e28`) or exit `checksum failed`
assert(aligned == 512 && csum > 0, `aligns to 32-byte boundary and computes checksum`)
print(aligned, csum)
```

Back to [Standard Library Index](index.md).
