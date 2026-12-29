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
bash install.sh --archive prpl-v1.0.0-alpha.8.8-linux-x86_64.tar.gz
export PATH="$HOME/.local/bin:$PATH"
prpl --version
prpl-task --version
prpl-grep -V
prpl-jq -V
```

Check that all four tools report the archive version. The installer checks the staged tools before replacing the current installation.
If a tool is missing or reports another version, download the matching archive and checksum file again.

### Standalone Static CLI Tools (`prpl-jq`, `prpl-grep` and `prpl-task`)

For individual tools, download the corresponding archives from the same release. Extract them in your download directory.

```bash
tar -xzf prpl-task-v1.0.0-alpha.8.8-linux-x86_64.tar.gz
tar -xzf prpl-jq-v1.0.0-alpha.8.8-linux-x86_64.tar.gz
tar -xzf prpl-grep-v1.0.0-alpha.8.8-linux-x86_64.tar.gz
```

### Rootless OCI Toolchain Container

Use a rootless Docker daemon. Check that `docker info --format '{{json .SecurityOptions}}'` lists `name=rootless`. Run these commands from the PRPL source checkout.

```bash
docker build -f packaging/Dockerfile.toolchain -t prpl-toolchain:1.0.0-alpha.8.8 .
docker run --rm prpl-toolchain:1.0.0-alpha.8.8 --version
```

The toolchain container runs as non-root user `10001:10001`. It includes `gcc` for native builds out of the box.

### Release outputs and package manager manifests

| Platform | Manifest Path | Status |
| :--- | :--- | :--- |
| Linux x86_64 Tarball + `install.sh` | `dist/prpl-v1.0.0-alpha.8.8-linux-x86_64.tar.gz` | Built by the packager |
| Browser WASM Bundle | `dist/prpl-v1.0.0-alpha.8.8-wasm-bundle.tar.gz` | Built by the packager |
| OCI Toolchain Container | `packaging/Dockerfile.toolchain` | Local build recipe |
| Debian / Ubuntu APT | `packaging/apt/control` | Package spec |
| Homebrew (macOS & Linux) | `Formula/prpl.rb` | Generated from `packaging/distribution.toml` |
| Windows Scoop | `bucket/prpl.json` | Generated from `packaging/distribution.toml` |
| Windows WinGet | `packaging/winget/thecharge.prpl.yaml` | Generated from `packaging/distribution.toml` |
| Windows PowerShell Installer | `packaging/windows/install.ps1` | Generated from `packaging/distribution.toml` |
| Linux Snapcraft | `packaging/snap/snapcraft.yaml` | Generated from `packaging/distribution.toml` |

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
