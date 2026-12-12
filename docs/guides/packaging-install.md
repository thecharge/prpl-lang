# Packaging and Clean-Host Install Guide

PRPL ships as a single standalone native binary under the MIT license.
Users need zero Rust, zero Python, and zero system Z3 libraries to install or run PRPL.

## Clean-Host Installation Options

### Universal Shell Installer (Linux & macOS)

```bash
# Install from a downloaded archive or release URL with SHA-256 verification
./scripts/install.sh --archive ./dist/prpl-1.0.0-linux-x86_64.tar.gz
```

### Rootless OCI Toolchain Container

```bash
docker build -f packaging/Dockerfile.toolchain -t prpl-toolchain:1.0.0 .
docker run --rm prpl-toolchain:1.0.0 --version
```

The toolchain container runs as non-root user `10001:10001` and includes `gcc` so `prpl build` produces native binaries out of the box.

### Package Manager Manifests

| Platform | Manifest Path |
| :--- | :--- |
| Homebrew (macOS & Linux) | `packaging/homebrew/prpl.rb` |
| Debian / Ubuntu APT | `packaging/apt/control` |
| Windows WinGet | `packaging/winget/prpl.yaml` |
| OCI Toolchain Container | `packaging/Dockerfile.toolchain` |

## Reproducible Builds, SBOM, and Provenance

Run the release packaging pipeline locally to reproduce bit-for-bit identical release binaries:

```bash
./scripts/package_release.sh --verify
```

The script compiles stripped `--release` binaries in two independent directories and verifies identical SHA-256 digests.
It emits a CycloneDX 1.5 SBOM including vendored Z3 and writes SLSA v1.0 provenance.
Finally, it verifies native `prpl run` and `prpl build` inside a clean Docker host.
