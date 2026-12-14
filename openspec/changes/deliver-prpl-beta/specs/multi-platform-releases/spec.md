## ADDED Requirements

### Requirement: Multi-OS and multi-arch reproducible release matrix with explicit target aliases
`scripts/package_release.sh` SHALL produce reproducible, checksummed, SBOM-attested, standalone release bundles for:
- `x86_64-unknown-linux-musl` (`linux-x86_64`)
- `aarch64-unknown-linux-musl` (`linux-aarch64`)
- `aarch64-apple-darwin` (`macos-arm64`, aliased identically to `macos-aarch64` across CLI, docs, and installer per `Gap 15`/`Gap 22`)
- `x86_64-pc-windows-gnu` (`windows-x86_64`, cross-compiled reproducibly via `zig cc`/MinGW)

Every target archive SHALL package **all three executables** (`prpl`, `prpl-grep`, `prpl-jq`), `LICENSE`, and man/help docs, verified by `SHA256SUMS.txt` and CycloneDX 1.5 SBOM (`Gap 15`). Failed builds MUST abort atomically without leaving partial or zero-byte artifacts (`Gap 22`).

#### Scenario: Cross-target release matrix builds and verifies archive integrity (`B17a`, `B17b`)
- **WHEN** `scripts/package_release.sh` builds each supported target triple twice in separate clean build directories on one machine
- **THEN** every target produces reproducible standalone archives with valid headers (`ELF`/`Mach-O`/`PE`), all three executables (`prpl`, `prpl-grep`, `prpl-jq`), matching `SHA256SUMS.txt`, pure CLI builds omitting optional HTTP/TLS/SQLite symbols, and passing smoke tests (`prpl about`, `prpl check`, `prpl-grep` 54/54, `prpl-jq` 40/40) natively or via QEMU/clean host.

### Requirement: Single-candidate SLSA provenance matching every shipped subject (`Gap 32`)
`scripts/package_release.sh` SHALL generate `SHA256SUMS.txt`, CycloneDX SBOM, and SLSA v1 provenance (`*.slsa.intoto.jsonl`) as the **final step** after all desktop tarballs and `wasm-bundle.tar.gz` are finalized, binding every subject digest and git commit SHA to the exact release candidate.

#### Scenario: Tampered or stale WASM provenance subject rejected (`B17c`)
- **WHEN** the verification script checks `SHA256SUMS.txt` and `*.slsa.intoto.jsonl` against every shipped archive (including `wasm-bundle.tar.gz`) and a negative control substitutes a stale WASM bundle with matching local checksums
- **THEN** verification passes when every archive digest and revision matches the provenance statement and fails non-zero whenever any subject digest, builder identity, or commit SHA disagrees.

### Requirement: OS-aware, rollback-safe `install.sh` and PowerShell `install.ps1` (`Gap 15`)
The release bundle SHALL ship an OS/arch-detecting `install.sh` (`linux-x86_64`, `linux-aarch64`, `macos-arm64`/`macos-aarch64`) and `install.ps1` (`windows-x86_64`) that install all three binaries (`prpl`, `prpl-grep`, `prpl-jq`) plus man pages, support paths containing spaces, verify SHA-256 digests before modifying the destination, and roll back cleanly on interrupted upgrades.

#### Scenario: Tampered or interrupted install preserves working installation (`B17b`)
- **WHEN** `install.sh` or `install.ps1` runs an upgrade against a tampered tarball or encounters an interruption mid-download
- **THEN** the installer MUST abort with non-zero exit code and leave the previously installed working binaries and hashes intact.
