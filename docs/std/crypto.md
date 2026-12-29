# `std/crypto`

SHA-256/512, BLAKE3, HKDF, AES-256-GCM, ChaCha20-Poly1305, Ed25519, X25519, JWT, and PASETO.

## When to use

Use `std/crypto` for hashing, AEAD encryption, digital signatures, and auth tokens.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `sha256` | `crypto.sha256(data: text): text` | Compute the lowercase hex FIPS 180-4 SHA-256 digest. |
| `hmac_sha256` | `crypto.hmac_sha256(key: text, data: text): text` | Compute the lowercase hex RFC 2104 HMAC-SHA256 authentication tag. |
| `hkdf_sha256` | `crypto.hkdf_sha256(ikm: text, salt: text, info: text, len: int): text or ValidationError` | Derive `len` bytes of key material using RFC 5869 HKDF-SHA256 (returned as hex). |
| `encrypt` | `crypto.encrypt(key_hex: text, nonce_hex: text, plaintext: text, aad?: text): text or ValidationError` | Encrypt and authenticate UTF-8 plaintext with RFC 8439 ChaCha20-Poly1305 AEAD. |
| `decrypt` | `crypto.decrypt(key_hex: text, nonce_hex: text, sealed_hex: text, aad?: text): text or ValidationError` | Verify tag in constant time and decrypt RFC 8439 ChaCha20-Poly1305 ciphertext. |
| `constant_time_eq` | `crypto.constant_time_eq(a: text, b: text): bool` | Compare two secrets or MAC tags in constant time. |
| `random_hex` | `crypto.random_hex(byte_len: int): text or ValidationError` | Generate `byte_len` cryptographically secure random bytes as lowercase hex. |
| `sha512` | `crypto.sha512(data: text): text` | Compute the lowercase hex FIPS 180-4 SHA-512 digest. |
| `blake3` | `crypto.blake3(data: text): text` | Compute the lowercase hex 256-bit BLAKE3 digest. |
| `hmac_sha512` | `crypto.hmac_sha512(key: text, data: text): text` | Compute the lowercase hex RFC 2104 HMAC-SHA512 authentication tag. |
| `pbkdf2_sha256` | `crypto.pbkdf2_sha256(password: text, salt: text, iterations: int, dk_len: int): text or ValidationError` | Derive key material using RFC 2898 PBKDF2-HMAC-SHA256 (returned as lowercase hex). |
| `aes256_gcm_encrypt` | `crypto.aes256_gcm_encrypt(key_hex: text, nonce_hex: text, plaintext: text, aad?: text): text or ValidationError` | Encrypt and authenticate UTF-8 plaintext with NIST SP 800-38D AES-256-GCM. |
| `aes256_gcm_decrypt` | `crypto.aes256_gcm_decrypt(key_hex: text, nonce_hex: text, sealed_hex: text, aad?: text): text or ValidationError` | Verify tag and decrypt AES-256-GCM ciphertext back into UTF-8 plaintext. |
| `ed25519_keygen` | `crypto.ed25519_keygen(): record or ValidationError` | Generate an RFC 8032 Ed25519 keypair `{ private_hex, public_hex }`. |
| `ed25519_sign` | `crypto.ed25519_sign(private_hex: text, message: text): text or ValidationError` | Sign message with a 32-byte hex Ed25519 private seed and return a 64-byte hex signature. |
| `ed25519_verify` | `crypto.ed25519_verify(public_hex: text, message: text, sig_hex: text): bool or ValidationError` | Verify an RFC 8032 Ed25519 signature against a 32-byte hex public key. |
| `x25519_keygen` | `crypto.x25519_keygen(): record or ValidationError` | Generate an RFC 7748 X25519 keypair `{ private_hex, public_hex }`. |
| `x25519_shared_secret` | `crypto.x25519_shared_secret(private_hex: text, peer_public_hex: text): text or ValidationError` | Compute an RFC 7748 X25519 Diffie-Hellman shared secret as lowercase hex. |
| `random_bytes` | `crypto.random_bytes(byte_len: int): text or ValidationError` | Generate `byte_len` cryptographically secure OS CSPRNG bytes as lowercase hex. |
| `jwt_sign_hs256` | `crypto.jwt_sign_hs256(payload_json: text, secret: text): text or ValidationError` | Sign a JSON payload string as an RFC 7519 HS256 JWT. |
| `jwt_verify_hs256` | `crypto.jwt_verify_hs256(token: text, secret: text): text or ValidationError` | Verify an RFC 7519 HS256 JWT signature and return its decoded payload JSON. |
| `jwt_eddsa_sign` | `crypto.jwt_eddsa_sign(payload_json: text, private_hex: text): text or ValidationError` | Sign a JSON payload as an RFC 8037 EdDSA (Ed25519) compact JWT. |
| `jwt_eddsa_verify` | `crypto.jwt_eddsa_verify(token: text, public_hex: text, now_unix?: int): text or ValidationError` | Verify an RFC 8037 EdDSA JWT and optional `exp` timestamp, returning its decoded payload JSON. |
| `jwks_export_ed25519` | `crypto.jwks_export_ed25519(kid: text, public_hex: text): text or ValidationError` | Export a 32-byte hex Ed25519 public key as an RFC 7517 OKP JWKS JSON document. |
| `jwks_verify_jwt` | `crypto.jwks_verify_jwt(jwks_json: text, kid: text, token: text, now_unix?: int): text or ValidationError` | Look up an Ed25519 key by `kid` in a JWKS document and verify an EdDSA JWT. |
| `paseto_v4_public_sign` | `crypto.paseto_v4_public_sign(private_hex: text, message: text, footer?: text, implicit?: text): text or ValidationError` | Sign a message with PASETO v4.public (Ed25519 + PAE) and optional footer and implicit assertion. |
| `paseto_v4_public_verify` | `crypto.paseto_v4_public_verify(public_hex: text, token: text, implicit?: text): record or ValidationError` | Verify a PASETO v4.public token and return `{ message, footer }`. |
| `paseto_v4_local_encrypt` | `crypto.paseto_v4_local_encrypt(key_hex: text, nonce_hex: text, message: text, footer?: text, implicit?: text): text or ValidationError` | Encrypt and authenticate a message with PASETO v4.local (XChaCha20 + BLAKE2b). |
| `paseto_v4_local_decrypt` | `crypto.paseto_v4_local_decrypt(key_hex: text, token: text, implicit?: text): record or ValidationError` | Authenticate and decrypt a PASETO v4.local token, returning `{ message, footer }`. |

## Errors, faults, and complexity

- **Errors and faults:** Invalid keys, bad nonces, or tampered ciphertexts return `ValidationError`.
- **Complexity:** Hashing and AEAD run in `O(n)` over message length.

## Runnable example

```prpl
use `std/crypto`
let key = crypto.hkdf_sha256(`master`, `salt`, `ctx`, 32) or exit `hkdf failed`
let nonce = `070000004041424344454647`
let sealed = crypto.encrypt(key, nonce, `secret`, `v1`) or exit `encrypt failed`
let plain = crypto.decrypt(key, nonce, sealed, `v1`) or exit `decrypt failed`
assert(plain == `secret`, `AEAD round-trip succeeds`)
print(plain)
```

Back to [Standard Library Index](index.md).
