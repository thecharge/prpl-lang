## ADDED Requirements

### Requirement: Cryptographically authenticated gate evidence receipts
`scripts/release_pipeline.py` and `scripts/release_receipts.py` SHALL require every gate receipt to include `exit_code == 0`, an explicit passing `status`, a 64-hex `output_sha256`, distinct per-gate `verifier_digest` values (rejecting identical-SHA synthetic clones), and valid cryptographic authentication (`local-hmac-sha256` in local mode or pinned `ed25519` in portable mode).

#### Scenario: Synthetic 13-receipt fixture with identical SHAs or missing status is rejected
- **WHEN** `verify_evidence_receipts` is invoked with 13 synthetic receipts sharing identical SHA-256 values, omitting `status`/`exit_code`, or lacking a valid MAC/signature
- **THEN** verification fails closed with explicit diagnostic errors and refuses to seal `prepush-seal.json`

### Requirement: Immutable sealed-candidate tag binding and all-5-platform CI verification
Release publication SHALL forbid silent `git tag -f` drift, SHALL verify `SLSA gitCommit == tag commit` before publishing, SHALL keep post-tag package-manager manifest updates off the binary tag, and SHALL execute cross-target unit tests, functional tool smoke tests, VM-vs-native parity, and TLS capability probes on all 5 native platforms.

#### Scenario: Provenance commit mismatch blocks release publication
- **WHEN** `prpl-v<VERSION>.slsa.intoto.jsonl` declares a `gitCommit` different from `refs/tags/v<VERSION>^{commit}`
- **THEN** `verify_release_assets.py` and `release_publication.py` exit non-zero and abort publication

### Requirement: Build commit identity in prpl --version and immutable hotfix versioning
`prpl --version` SHALL print both the semantic version and the 8-character build commit SHA (`prpl <VERSION> (<SHORT_SHA>)`), and any released binary hotfix SHALL bump the version identifier rather than publishing two distinct binaries under one version string.

#### Scenario: prpl --version reports exact build commit SHA deterministically
- **WHEN** `prpl --version` runs on a packaged binary built from commit `<SHA>`
- **THEN** output includes `<VERSION>` and the exact 8-char lowercase hex prefix of `<SHA>` while preserving bit-for-bit reproducible builds
