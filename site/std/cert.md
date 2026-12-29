# `std/cert`

X.509 PEM certificate parsing, chain verification, CSR signing, and self-signed generation.

## When to use

Use `std/cert` to inspect TLS certificates or generate local HTTPS certs.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `parse_pem` | `cert.parse_pem(pem: text): record or ValidationError` | Parse a PEM-encoded X.509 certificate and return its metadata record. |
| `inspect_pem` | `cert.inspect_pem(pem: text): record or ValidationError` | Inspect subject, issuer, SANs, validity window, CA flag, and SHA-256 fingerprint of a PEM certificate. |
| `fingerprint_sha256` | `cert.fingerprint_sha256(pem: text): text or ValidationError` | Compute the lowercase hex SHA-256 DER fingerprint of a PEM certificate. |
| `is_valid_at` | `cert.is_valid_at(pem: text, unix_secs: int): bool or ValidationError` | Return true when unix_secs falls within the certificate not_before..not_after window. |
| `verify_hostname` | `cert.verify_hostname(pem: text, host: text): bool or ValidationError` | Verify a hostname against RFC 6125 SAN DNS names or subject CN. |
| `verify_chain` | `cert.verify_chain(leaf_pem: text, ca_pem: text, now_secs: int): bool or ValidationError` | Check that leaf_pem matches signature from ca_pem and both are valid at now_secs. |
| `generate_self_signed` | `cert.generate_self_signed(cn: text, sans: text[], days: int): record or ValidationError` | Generate a self-signed Ed25519 X.509 v3 CA certificate and PKCS#8 private key PEM. |
| `create_csr` | `cert.create_csr(cn: text, sans: text[]): record or ValidationError` | Generate an Ed25519 PKCS#10 certificate signing request and PKCS#8 private key PEM. |
| `sign_csr` | `cert.sign_csr(csr_pem: text, ca_cert_pem: text, ca_key_pem: text, days: int): text or ValidationError` | Verify a PKCS#10 CSR and sign an X.509 v3 leaf certificate with the CA key. |

## Errors, faults, and complexity

- **Errors and faults:** Malformed PEM blocks or failed hostname checks return `ValidationError`.
- **Complexity:** Parsing and signature verification scale with key size and chain length.

## Runnable example

```prpl
use `std/cert`
let pair = cert.generate_self_signed(`api.local`, [`api.local`], 30) or exit `cert failed`
let ok = cert.verify_hostname(pair.cert_pem, `api.local`) or false
assert(ok && pair.cert_pem.contains(`BEGIN CERTIFICATE`), `self-signed cert verifies hostname`)
print(ok)
```

Back to [Standard Library Index](index.md).
