## ADDED Requirements

### Requirement: Multi-OS and multi-arch reproducible release matrix
`scripts/package_release.sh` SHALL produce checksummed, SBOM-attested, standalone release bundles for:
- `x86_64-unknown-linux-musl` (`linux-x86_64`)
- `aarch64-unknown-linux-musl` (`linux-aarch64`)
- `aarch64-apple-darwin` (`macos-arm64`)
- `x86_64-pc-windows-msvc` or `x86_64-pc-windows-gnu` (`windows-x86_64`)

Each target archive SHALL package `prpl`, `prpl-grep`, `prpl-jq`, `LICENSE`, and man/help docs, verified by `SHA256SUMS.txt` and CycloneDX 1.5 SBOM.

#### Scenario: Cross-target release matrix builds and verifies archive integrity
- **WHEN** the release packager runs for each supported target triple
- **THEN** every target produces a standalone archive with valid executable headers (`ELF`/`Mach-O`/`PE`), matching `SHA256SUMS.txt`, and passing smoke tests (`prpl about`, `prpl check`, `prpl-grep`, `prpl-jq`) natively or via QEMU/emulation where host differs.

### Requirement: OS-aware `install.sh` and PowerShell `install.ps1`
The release bundle SHALL ship an OS/arch-detecting `install.sh` (Linux `x86_64`/`aarch64`, macOS `arm64`) and `install.ps1` (Windows `x86_64`) that verify SHA-256 checksums before placing binaries in the user's PATH.

#### Scenario: Installer rejects tampered tarball before extraction
- **WHEN** `install.sh` or `install.ps1` verifies a download whose SHA-256 digest does not match `SHA256SUMS.txt`
- **THEN** the installer MUST abort with non-zero exit code without installing any binary.
