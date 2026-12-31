---
name: prpl-security-and-compliance
description: Enforce constant-time cryptography, native hardening, checked C11 arithmetic, OS CSPRNG, and supply-chain compliance.
---

## Trigger

Load before editing crypto, TLS, `crates/prpl-backend-c11/c_src/*`, `runtime/c11/*`, backends, `security/`, `deny.toml`, or packaging.

## Security And Compliance Rules

1. Never use secret-dependent table lookups or branches in AES, GHASH, ECC, or PQC code.
2. Zeroize all key schedules, nonces, and secret buffers before stack release.
3. Under `--fips` or `PRPL_FIPS=1`, delegate crypto and TLS to a validated FIPS provider.
4. Never claim PRPL custom cryptography is FIPS-validated.
5. Never call `execlp`, `system`, or `popen` in native runtime C11 code.
6. Load PEM keys in memory and enforce `TLS1_2_VERSION` as the minimum protocol version.
7. Use fail-closed OS CSPRNG (`getrandom(2)` or `BCryptGenRandom`) with zero LCG fallback.
8. Emit PIE, Full RELRO, NX stack, stack protector, fortify, and zero auto-init hardening flags.
9. Use checked C11 overflow arithmetic, check every pointer for `NULL`, and ban unsafe C string APIs.
10. Keep zero copyleft crates, verify installer SHA-256 digests, and ship complete CycloneDX SBOMs.

## Verification Commands

```sh
cargo deny check advisories licenses bans sources
PRPL_BIN="$PWD/target/debug/prpl" python3 -B tests/security/run_stride_suite.py
bash scripts/verify_runtime_c11.sh
```
