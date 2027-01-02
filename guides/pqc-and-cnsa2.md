# Post-Quantum Cryptography and CNSA 2.0 Guide

PRPL ships pure-MIT post-quantum cryptography in `std/pqc` across the VM and C11 backends.
This guide explains how to configure CNSA 2.0 profiles, hybrid key exchange, dual-signed packages, and CBOM reports.

## CNSA 2.0 Primitives in `std/pqc`

PRPL provides NIST Category-5 algorithms for long-term government and enterprise security:

- `ML-KEM-1024` (FIPS 203): `pqc.mlkem1024_keygen`, `pqc.mlkem1024_encaps`, `pqc.mlkem1024_decaps`.
- `ML-DSA-87` (FIPS 204): `pqc.mldsa87_keygen`, `pqc.mldsa87_sign`, `pqc.mldsa87_verify` with optional `ctx` domain separation.
- `SLH-DSA-SHAKE-256f` (FIPS 205): `pqc.slh_dsa_256f_keygen`, `pqc.slh_dsa_256f_sign`, `pqc.slh_dsa_256f_verify`.
- `LMS-SHA256/192` (SP 800-208): `pqc.lms_sha256_192_verify` for single-tree firmware verification.

Both VM and C11 zeroize secret keys, NTT polynomials, and ephemeral nonces before stack release.

## SP 800-227 Hybrid KEM Combiners

Use hybrid combiners during the transition from classical to post-quantum key exchange:

- `X25519MLKEM768`: `pqc.x25519_mlkem768_keygen`, `pqc.x25519_mlkem768_encaps`, `pqc.x25519_mlkem768_decaps`.
- `SecP384r1MLKEM1024`: `pqc.p384_mlkem1024_combine` binds both secrets, ciphertexts, and public keys using SHA3-256.

Both combiners reject all-zero classical shared secrets and invalid ciphertext lengths fail-closed.

## Post-Quantum TLS 1.3

The C11 TLS runtime requests hybrid and CNSA 2.0 key exchange groups through OpenSSL `SSL_CTX_set1_groups_list`:

- Default and `pqc-hybrid`: `X25519MLKEM768:SecP256r1MLKEM768:SecP384r1MLKEM1024:MLKEM1024`.
- `pqc-cnsa2`: enforces `TLS 1.3` minimum and prefers `MLKEM1024:SecP384r1MLKEM1024`.

On OpenSSL builds older than 3.5, the runtime falls back cleanly to classical groups and records telemetry.

## Dual-Signed Packages (`prpl-release-v3`)

Package and release signatures support hybrid `ed25519+mldsa87`, pure `mldsa87`, and `lms-sha256-192` modes.
Under `ed25519+mldsa87`, PRPL verifies both signatures fail-closed.
Tampering either signature or the archive rejects the package with `E033`.

## Enforcing Crypto-Agility Profiles

Set `[security] crypto_profile` in `pkg.toml` to enforce migration policy at compile time:

```toml
[security]
crypto_profile = "pqc-cnsa2"
```

- `pqc-hybrid`: warns (`W001`) on standalone `Ed25519`, `X25519`, and `P-256`, while permitting hybrid KEMs.
- `pqc-cnsa2`: fails closed (`E036`) on standalone `Ed25519`, `X25519`, `P-256`, `DSA`, and deprecated DH groups.

## Generating a CycloneDX 1.6 CBOM

Run `prpl audit --cbom out.cdx.json` to emit a CycloneDX 1.6 Cryptographic Bill of Materials.
The report lists every detected primitive, TLS protocol, NIST quantum security category, and USG 2026 deprecation status.
