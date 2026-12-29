# `std/bits`

Fixed-width bitwise masks, rotations, leading/trailing zero counts, and wrapping arithmetic.

## When to use

Use `std/bits` for protocol flags, hardware registers, and crypto bit shifts.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | Yes | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `and` | `bits.and(a: int, b: int): int` | Bitwise AND. |
| `or` | `bits.or(a: int, b: int): int` | Bitwise OR. |
| `xor` | `bits.xor(a: int, b: int): int` | Bitwise XOR. |
| `not` | `bits.not(a: int): int` | Bitwise NOT. |
| `shl` | `bits.shl(a: int, n: int): int` | Logical shift left. |
| `shr` | `bits.shr(a: int, n: int): int` | Logical shift right. |
| `rotl` | `bits.rotl(a: int, n: int): int` | Rotate bits left. |
| `rotr` | `bits.rotr(a: int, n: int): int` | Rotate bits right. |
| `popcount` | `bits.popcount(a: int): int` | Count set bits. |
| `clz` | `bits.clz(a: int): int` | Count leading zero bits. |
| `ctz` | `bits.ctz(a: int): int` | Count trailing zero bits. |
| `add_carry` | `bits.add_carry(a: int, b: int, carry_in?: int): { value: int, carry: bool } \| { sum: int, carry: int }` | Two operands return the wrapped value and a Boolean flag. A third operand adds an incoming carry. |
| `sub_borrow` | `bits.sub_borrow(a: int, b: int): { value: int, borrow: bool }` | Wrapping subtraction with borrow flag. |
| `wrap_add` | `bits.wrap_add(a: int, b: int): int` | Wrapping 64-bit integer addition. |
| `wrap_sub` | `bits.wrap_sub(a: int, b: int): int` | Wrapping 64-bit integer subtraction. |
| `wrap_mul` | `bits.wrap_mul(a: int, b: int): int` | Wrapping 64-bit integer multiplication. |

## Errors, faults, and complexity

- **Errors and faults:** Invalid bit widths or shifts return `ValidationError` or fault `F003`.
- **Complexity:** Every bit operation runs in `O(1)` time and `O(1)` space.

## Runnable example

```prpl
use `std/bits`
let masked = bits.and(0b1101, 0b0111)
let count = bits.popcount(masked)
assert(masked == 5 && count == 2, `popcount of 0b0101 is 2`)
print(masked, count)
```

Back to [Standard Library Index](index.md).
