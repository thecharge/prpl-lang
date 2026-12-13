# Packaging and Clean-Host Install Guide

PRPL `v1.0.0-alpha.2` ships under the MIT license.
Users need zero Rust, zero Python, and zero external Z3 libraries to install or run PRPL.
Native `prpl build` compiles static musl user binaries with `zig cc` or `gcc`.

```mermaid
flowchart LR
  Archive["Release Tarball + SHA256SUMS.txt"] --> Verify["install.sh (SHA-256 Check)"]
  Verify --> Bin["~/.local/bin/prpl + man(1)"]
  Bin --> Run["prpl run --vm / prpl build"]
```

## Clean-Host Installation Options

### Shell Installer (Linux x86_64)

```bash
# Install from a downloaded archive with automatic sibling SHA256SUMS.txt verification
./scripts/install.sh --archive ./dist/prpl-v1.0.0-alpha.2-linux-x86_64.tar.gz
```

### Standalone Static CLI Tools (`prpl-jq` & `prpl-grep`)

The release ships prebuilt 100% static zero-dependency Linux musl binaries for both benchmark tools.

```bash
tar -xzf dist/prpl-jq-v1.0.0-alpha.2-linux-x86_64.tar.gz
tar -xzf dist/prpl-grep-v1.0.0-alpha.2-linux-x86_64.tar.gz
```

### Rootless OCI Toolchain Container

```bash
docker build -f packaging/Dockerfile.toolchain -t prpl-toolchain:1.0.0-alpha.2 .
docker run --rm prpl-toolchain:1.0.0-alpha.2 --version
```

The toolchain container runs as non-root user `10001:10001`. It includes `gcc` for native builds out of the box.

### Package Manager Manifests

| Platform | Manifest Path | Status |
| :--- | :--- | :--- |
| Linux x86_64 Tarball + `install.sh` | `dist/prpl-v1.0.0-alpha.2-linux-x86_64.tar.gz` | Shipped |
| Browser WASM Bundle | `dist/prpl-v1.0.0-alpha.2-wasm-bundle.tar.gz` | Shipped |
| OCI Toolchain Container | `packaging/Dockerfile.toolchain` | Shipped |
| Debian / Ubuntu APT | `packaging/apt/control` | Package spec |
| Homebrew (macOS & Linux) | `packaging/homebrew/prpl.rb` | Multi-OS CI template |
| Windows WinGet | `packaging/winget/prpl.yaml` | Multi-OS CI template |

The Linux installer also installs `prpl-grep` and `prpl-jq` under the selected prefix.

## Reproducible Builds, SBOM, and Provenance

Run the release packager locally to build and verify all release bundles.

```bash
./scripts/package_release.sh --verify
```

The script verifies identical SHA-256 digests across two independent builds.
It emits a CycloneDX 1.5 SBOM, multi-subject SLSA v1.0 provenance, and `SHA256SUMS.txt`.
See [Building From Source](building-from-source.md) for compiler prerequisites.

Release provenance remains unsigned for this alpha. Checksums alone cannot authenticate the publisher.
Download all listed assets and check them with `sha256sum --check SHA256SUMS.txt`.
