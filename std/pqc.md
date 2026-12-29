# `std/pqc`

NIST post-quantum cryptography: SHA-3, SHAKE, ML-KEM-768, ML-DSA-65, and SLH-DSA.

## When to use

Use `std/pqc` for quantum-resistant key encapsulation and digital signatures.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `sha3_256` | `pqc.sha3_256(hex: text): text or ValidationError` | Compute the FIPS 202 SHA3-256 digest over hex-encoded bytes as lowercase hex. |
| `sha3_512` | `pqc.sha3_512(hex: text): text or ValidationError` | Compute the FIPS 202 SHA3-512 digest over hex-encoded bytes as lowercase hex. |
| `shake128` | `pqc.shake128(hex: text, out_len: int): text or ValidationError` | Compute FIPS 202 SHAKE128 XOF output of `out_len` bytes over hex-encoded input. |
| `shake256` | `pqc.shake256(hex: text, out_len: int): text or ValidationError` | Compute FIPS 202 SHAKE256 XOF output of `out_len` bytes over hex-encoded input. |
| `mlkem768_keygen` | `pqc.mlkem768_keygen(d_hex: text, z_hex: text): record or ValidationError` | Generate a deterministic FIPS 203 ML-KEM-768 keypair `{ ek, dk }` from two 32-byte hex seeds. |
| `mlkem768_encaps` | `pqc.mlkem768_encaps(ek_hex: text, m_hex: text): record or ValidationError` | Encapsulate a 32-byte seed `m_hex` under ML-KEM-768 `ek_hex`, returning `{ ct, ss }`. |
| `mlkem768_decaps` | `pqc.mlkem768_decaps(dk_hex: text, ct_hex: text): text or ValidationError` | Decapsulate an ML-KEM-768 ciphertext with implicit rejection, returning the 32-byte shared secret hex. |
| `mldsa65_keygen` | `pqc.mldsa65_keygen(seed_hex: text): record or ValidationError` | Generate a deterministic FIPS 204 ML-DSA-65 keypair `{ pk, sk }` from a 32-byte hex seed. |
| `mldsa65_sign` | `pqc.mldsa65_sign(sk_hex: text, msg: text): text or ValidationError` | Sign UTF-8 text with a FIPS 204 ML-DSA-65 secret key and return the lowercase hex signature. |
| `mldsa65_verify` | `pqc.mldsa65_verify(pk_hex: text, msg: text, sig_hex: text): bool or ValidationError` | Verify a FIPS 204 ML-DSA-65 signature over UTF-8 text. |
| `slh_dsa_keygen` | `pqc.slh_dsa_keygen(sk_seed_hex: text, sk_prf_hex: text, pk_seed_hex: text): record or ValidationError` | Generate a deterministic FIPS 205 SLH-DSA-SHAKE-128f keypair `{ pk, sk }` from three 16-byte hex seeds. |
| `slh_dsa_sign` | `pqc.slh_dsa_sign(sk_hex: text, msg: text): text or ValidationError` | Sign UTF-8 text with a FIPS 205 SLH-DSA-SHAKE-128f secret key and return the lowercase hex signature. |
| `slh_dsa_verify` | `pqc.slh_dsa_verify(pk_hex: text, msg: text, sig_hex: text): bool or ValidationError` | Verify a FIPS 205 SLH-DSA-SHAKE-128f signature over UTF-8 text. |

## Errors, faults, and complexity

- **Errors and faults:** Malformed keys or failed signature verification return `ValidationError` or `false`.
- **Complexity:** Hashing is `O(n)`; lattice keygen/sign/verify run in constant time per key.

## Runnable example

```prpl
use `std/pqc`
let digest = pqc.sha3_256(`7072706c`) or exit `sha3 failed`
let xof = pqc.shake128(`7072706c`, 16) or exit `shake failed`
assert(digest.len == 64 && xof.len == 32, `SHA3-256 and SHAKE128 return expected hex lengths`)
print(digest.len, xof.len)
```

Back to [Standard Library Index](index.md).
