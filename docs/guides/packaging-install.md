# Packaging and Clean-Host Install Guide

PRPL uses the MIT license. The commands below use the alpha.8.6 file names.
The Linux archive includes the compiler and command-line tools.
Install Zig for static Linux builds. Host builds can also use GCC or Clang.

```mermaid
flowchart LR
  Archive["Release Tarball + SHA256SUMS.txt"] --> Verify["install.sh (SHA-256 Check)"]
  Verify --> Bin["Installed prpl compiler"]
  Verify --> Tools["prpl-jq, prpl-grep and prpl-task"]
  Bin --> Run["prpl run --vm / prpl build"]
```

## Clean-Host Installation Options

### Shell Installer (Linux x86_64)

Download the Linux archive, `install.sh`, and `SHA256SUMS.txt` from the same release.
Open a shell in the download directory.

```bash
bash install.sh --archive prpl-v1.0.0-alpha.8.6-linux-x86_64.tar.gz
export PATH="$HOME/.local/bin:$PATH"
```

### Standalone Static CLI Tools (`prpl-jq`, `prpl-grep` and `prpl-task`)

For individual tools, download the corresponding archives from the same release. Extract them in your download directory.

```bash
tar -xzf prpl-task-v1.0.0-alpha.8.6-linux-x86_64.tar.gz
tar -xzf prpl-jq-v1.0.0-alpha.8.6-linux-x86_64.tar.gz
tar -xzf prpl-grep-v1.0.0-alpha.8.6-linux-x86_64.tar.gz
```

### Rootless OCI Toolchain Container

Install Docker. Run these commands from the PRPL source checkout.

```bash
docker build -f packaging/Dockerfile.toolchain -t prpl-toolchain:1.0.0-alpha.8.6 .
docker run --rm prpl-toolchain:1.0.0-alpha.8.6 --version
```

The toolchain container runs as non-root user `10001:10001`. It includes `gcc` for native builds out of the box.

### Package Manager Manifests

| Platform | Manifest Path | Status |
| :--- | :--- | :--- |
| Linux x86_64 Tarball + `install.sh` | `dist/prpl-v1.0.0-alpha.8.6-linux-x86_64.tar.gz` | Shipped |
| Browser WASM Bundle | `dist/prpl-v1.0.0-alpha.8.6-wasm-bundle.tar.gz` | Shipped |
| OCI Toolchain Container | `packaging/Dockerfile.toolchain` | Shipped |
| Debian / Ubuntu APT | `packaging/apt/control` | Package spec |
| Homebrew (macOS & Linux) | `packaging/homebrew/prpl.rb` | Template |
| Windows WinGet | `packaging/winget/prpl.yaml` | Template |

The Linux installer also installs `prpl-task`, `prpl-grep` and `prpl-jq` under the selected prefix.

## Reproducible Builds, SBOM, and Provenance

Run the release packager from a clean source checkout. Choose an empty output directory.

```bash
./scripts/package_release.sh --verify dist/source-build
```

The script verifies identical SHA-256 digests across two independent builds.
It emits a CycloneDX 1.5 SBOM, multi-subject SLSA v1.0 provenance, and `SHA256SUMS.txt`.
See [Building From Source](building-from-source.md) for compiler prerequisites.

Release provenance remains unsigned for this alpha. Checksums alone cannot authenticate the publisher.
Download all listed assets and check them with `sha256sum --check SHA256SUMS.txt`.
