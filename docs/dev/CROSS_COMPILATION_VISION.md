# PRPL Multi-Architecture and Multi-OS Cross-Compilation Vision

PRPL compiles single-file and workspace programs into fast native binaries.
This document defines the architecture for Linux, BSD, Windows, and Apple targets.
It covers toolchains, async runtimes, standard libraries, GPU emitters, multi-arch containers, packaging, and zero-cost CI verification.

## 1. Support Matrix

PRPL targets deterministic builds across Linux, BSD, desktop, server, and mobile platforms.
PRPL cross-compiles all zero-SDK targets from Linux hosts using `zig cc`.
Optional native runners add hardware smoke checks for OS-specific kernels and GPUs.

| Platform | Target Triple | Artifact Type | Toolchain | CI Runner |
| :--- | :--- | :--- | :--- | :--- |
| Linux x86_64 musl | `x86_64-linux-musl` | Static ELF64 | `zig cc` | `ubuntu-latest` |
| Linux ARM64 musl | `aarch64-linux-musl` | Static ELF64 (NEON + LSE) | `zig cc` | `ubuntu-latest` / `ubuntu-24.04-arm` |
| Linux ARMv7 hard-float | `armv7-linux-musleabihf` | Static ELF32 (`arm-linux-musleabihf`) | `zig cc` | `ubuntu-latest` |
| Linux RISC-V 64 musl | `riscv64-linux-musl` | Static ELF64 | `zig cc` | `ubuntu-latest` |
| FreeBSD x64 / ARM64 | `x86_64-freebsd`, `aarch64-freebsd` | ELF64 | `zig cc` + BSD sysroot | Native FreeBSD or sysroot |
| OpenBSD / NetBSD x64 | `x86_64-openbsd`, `x86_64-netbsd` | ELF64 | `zig cc` + BSD sysroot | Native BSD or sysroot |
| Windows x64 / ARM64 GNU | `x86_64-windows-gnu`, `aarch64-windows-gnu` | PE32+ `.exe` | `zig cc` | `ubuntu-latest` (optional `windows-latest`) |
| Windows x64 / ARM64 MSVC | `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc` | PE32+ `.exe` | `clang-cl`, `lld-link`, `xwin` | `ubuntu-latest` (optional `windows-latest`) |
| macOS Apple Silicon | `aarch64-macos` (`aarch64-apple-darwin`) | `Mach-O` 64-bit | `zig cc`, `lld` | `ubuntu-latest` (optional `macos-14`) |
| macOS Intel | `x86_64-macos` (`x86_64-apple-darwin`) | `Mach-O` 64-bit | `zig cc`, `lld` | `ubuntu-latest` (optional `macos-14`) |
| macOS Universal2 | `universal2-apple-darwin` | Universal `Mach-O` (`llvm-lipo`) | `zig cc`, `llvm-lipo` | `ubuntu-latest` (optional `macos-14`) |
| `iOS` ARM64 | `aarch64-apple-ios` | Static library `.a` | `zig cc`, `llvm-ar` | `ubuntu-latest` (optional `macos-15`) |

## 1A. Linux Multi-Architecture and Multi-Arch OCI Containers

PRPL treats Linux ARM64, ARMv7, and RISC-V 64 as first-class static musl targets alongside x86_64.
All four targets link cleanly on any Linux host with zero external sysroot files via `zig cc`.

- **Linux ARM64 (`aarch64-linux-musl`)**: Targets servers (AWS Graviton, Ampere Altra) and edge devices (Raspberry Pi 4/5). Baseline ARMv8-A includes mandatory NEON SIMD, and release tuning can enable Large System Extensions (LSE) atomics on ARMv8.1+ hosts.
- **Linux ARMv7 (`armv7-linux-musleabihf`)**: Maps to `zig cc -target arm-linux-musleabihf -mcpu=generic+v7a` for 32-bit hard-float industrial gateways and single-board computers.
- **Linux RISC-V 64 (`riscv64-linux-musl`)**: Produces deterministic static ELF64 binaries for RISC-V Linux boards and cloud instances.
- **Multi-arch OCI containers**: `scripts/cross_release.sh oci` builds multi-architecture images for `linux/amd64,linux/arm64` via `docker buildx build --platform linux/amd64,linux/arm64`. Static musl binaries run inside `FROM scratch` or distroless layers with minimal attack surface.

## 1B. BSD Targets (FreeBSD, OpenBSD, NetBSD)

PRPL recognizes `x86_64-freebsd`, `aarch64-freebsd`, `x86_64-openbsd`, and `x86_64-netbsd` in `crates/prpl-backend-c11/src/cross.rs`.
`zig cc` does not bundle BSD libc sysroots.
Linking BSD executables requires a native BSD host or a local BSD sysroot passed to the linker.

- **Async reactor**: All three BSD kernels share `kqueue` (`EVFILT_READ`, `EVFILT_WRITE`, `EVFILT_TIMER`, `EVFILT_PROC`), matching the Darwin event-loop design.
- **Capability sandboxing**:
  - **FreeBSD**: Maps PRPL capability declarations to Capsicum (`cap_enter`, `cap_rights_limit`). Sandboxed processes cannot open file descriptors or sockets outside granted rights.
  - **OpenBSD**: Maps PRPL capabilities to `pledge(2)` promise sets and `unveil(2)` filesystem allowlists.
  - **NetBSD**: Uses POSIX/BSD resource limits and chroot/secmodel isolation where available.

## 2. Windows Targets

PRPL supports both GNU and MSVC targets on Windows.
Developers can cross-compile from Linux or build natively on Windows hosts.

### 2.1 Cross-Compilation Toolchains

Linux hosts cross-compile Windows GNU binaries with `zig cc`.
The driver in `crates/prpl-backend-c11/src/cross.rs` passes `-target x86_64-windows-gnu` or `-target aarch64-windows-gnu`.
This path requires zero external Windows SDK files.

Production enterprise builds also need the native MSVC ABI.
PRPL supports `x86_64-pc-windows-msvc` and `aarch64-pc-windows-msvc` using `clang-cl` and `lld-link`.
Linux hosts get MSVC CRT and Windows SDK headers through `xwin` into a local sysroot.
Native Windows runners invoke `clang-cl` or Visual Studio build tools directly.
Both drivers enforce `SOURCE_DATE_EPOCH=0`, `-ffile-prefix-map`, and `/Brepro` for deterministic PE outputs.

### 2.2 Runtime and Async Reactor

The C11 async runtime in `crates/prpl-backend-c11/c_src/async_reactor.c` uses `epoll` on Linux.
On Windows, PRPL replaces `epoll` with Input/Output Completion Ports (IOCP).

- The reactor creates a handle with `CreateIoCompletionPort`.
- Worker threads dequeue batches with `GetQueuedCompletionStatusEx`.
- Sockets, pipes, and timers submit overlapped I/O operations (`OVERLAPPED`).
- Cooperative tasks use Win32 fibers (`ConvertThreadToFiber` and `SwitchToFiber`) by default.
- An optional assembly fast path provides `prpl_ctx_swap` for the Windows x64 ABI.
- That fast path saves non-volatile registers `xmm6` through `xmm15`.
- It also updates Thread Information Block (TIB) stack base and limit fields in `gs:[0x08]` and `gs:[0x10]`.
- Updating TIB bounds keeps Structured Exception Handling (SEH) and stack probes safe during context switches.

### 2.3 Native Standard Library Mapping

PRPL avoids POSIX emulation layers on Windows.
Every standard library module calls native Win32 APIs directly.

| Module | Windows Native Implementation |
| :--- | :--- |
| `std/fs` | UTF-16 `FindFirstFileW`, `FindNextFileW`, `GetFileAttributesExW`, `CreateFileW`, `MoveFileExW` |
| `std/net` | Winsock2 (`WSAStartup`, `WSARecv`, `WSASend`, IOCP socket registration) |
| `std/http` | Native TLS via Windows `Schannel` or embedded `rustls` |
| `std/crypto` | Cryptographic random bytes via `BCryptGenRandom` |
| `std/os` | Process spawning via `CreateProcessW` and resource limits via Job Objects |
| Sandbox | Windows AppContainer and Restricted Tokens matching Linux Landlock LSM rules |

All file paths convert UTF-8 PRPL text to UTF-16 wide strings at the Win32 boundary.
Long paths use the `\\?\` prefix automatically when normalized.
Job Objects guarantee child processes stop cleanly when parent stages exit or hit memory limits.

### 2.4 GPU Targets on Windows

The GPU backend in `crates/prpl-backend-gpu` compiles pure PRPL kernels to portable compute formats.
On Windows, PRPL supports five compute paths:

- `DirectX 12` (DX12) compute shaders via SPIR-V or WGSL translation.
- Vulkan SPIR-V (`spirv.rs`) for cross-vendor discrete and integrated GPUs.
- WebGPU (`wgsl.rs`) for portable desktop and browser workloads.
- NVIDIA CUDA PTX (`ptx.rs`) for datacenter and workstation GPUs.
- AMD ROCm HIP (`hip.rs`) for supported AMD GPUs.

### 2.5 Windows Packaging, Signing, and CI

Every official Windows release ships verifiable installers and archives.

- Portable `.zip` archives match the layout used by `install.sh`.
- Enterprise installers ship as signed `.msi` packages and a `winget` manifest.
- Release binaries and installers receive `Authenticode` signatures.
- CI publishes `SHA256SUMS.txt`, SLSA v1.0 provenance, and a CycloneDX SBOM.
- GitHub Actions runs full build, unit, and native binary tests on `windows-latest`.

## 3. Apple Targets

PRPL treats Apple Silicon as a first-class native platform.
Intel macOS and `iOS` static libraries share the same Darwin runtime foundation.

### 3.1 Cross-Compilation, Native CI, and Licensing Boundaries

Apple `Xcode` SDK licenses restrict redistributing SDK headers and frameworks on non-Apple hardware.
PRPL respects these licensing boundaries strictly.

- Linux hosts cross-compile `Mach-O` binaries with `zig cc` using built-in `libSystem` definitions and clean-room `.tbd` stubs.
- PRPL never bundles or redistributes Apple SDK files in the repository or release artifacts.
- Developers linking proprietary frameworks locally on Linux must supply their own `SDKROOT` from `Xcode`.
- Optional Apple-hosted `macos-14` and `macos-15` runners verify Gatekeeper, `Metal`, and `Xcode` integration natively.

For `iOS`, `aarch64-apple-ios` emits a self-contained static library (`.a`) and C header.
App developers link that static library into `Xcode` projects without embedding a VM.

### 3.2 Runtime and Async Reactor

On Darwin, `async_reactor.c` drives asynchronous I/O with `kqueue`.

- Network sockets register `EVFILT_READ` and `EVFILT_WRITE` events.
- Sleep and deadline timers use `EVFILT_TIMER` directly in the kernel event loop.
- Child process monitoring uses `EVFILT_PROC` with `NOTE_EXIT`.
- On `aarch64-apple-darwin`, `prpl_ctx_swap` strictly preserves the `x18` platform register.
- Never clobber `x18`, because Darwin reserves it for thread-local runtime state.
- Context frames keep 16-byte stack alignment and remain compatible with Apple pointer authentication (`PAC`).

### 3.3 Native Standard Library Mapping

Darwin builds use native BSD and Apple framework interfaces for low overhead.

| Module | Apple Native Implementation |
| :--- | :--- |
| `std/fs` | `opendir`, `readdir`, `lstat`, and `getattrlistbulk` for fast directory scans |
| `std/http` | Native TLS via `Security.framework` or embedded `rustls` |
| `std/crypto` | Cryptographic random bytes via `SecRandomCopyBytes` |
| Concurrency | Low-overhead mutual exclusion via `os_unfair_lock` |
| Sandbox | Process isolation via `sandbox-exec` profiles and macOS/`iOS` Entitlements |

Directory listing tools like `prpl_lsd` use `getattrlistbulk` on macOS to reduce per-file syscalls.
Entitlements and sandbox profiles mirror the capability declarations checked by `prpl-check`.

### 3.4 GPU Targets on Apple

Apple platforms deprecate OpenCL and do not ship native Vulkan drivers.
PRPL targets Apple GPUs through two native paths in `crates/prpl-backend-gpu`:

- A dedicated Metal Shading Language (MSL) emitter in `crates/prpl-backend-gpu/src/msl.rs`.
- WebGPU (`wgsl.rs`) compiled onto Metal through native WebGPU runtimes.

The MSL emitter validates workgroup sizes, buffer bindings, and purity rules before code generation.
Host dispatch compiles and executes MSL compute pipelines through Metal framework bindings on macOS and `iOS`.

### 3.5 Apple Packaging, Notarization, and CI

Official Apple releases follow Apple Gatekeeper and supply-chain standards.

- CI builds `aarch64-apple-darwin` and `x86_64-apple-darwin` slices separately on Linux.
- `llvm-lipo` merges both slices into a single Universal2 multi-architecture binary.
- `rcodesign` signs release binaries on Linux with Hardened Runtime flags.
- `rcodesign notary-submit` notarizes and staples archives through Apple's Notary REST API.
- Users install macOS builds via a maintained Homebrew formula (`brew install prpl`).
- CI publishes `SHA256SUMS.txt`, SLSA v1.0 provenance, and a CycloneDX SBOM for every release.

## 4. Linux-Only Zero-Runner Cross-Compilation and Release Pipeline

PRPL can build, bundle, sign, notarize, and publish Windows and Apple releases from Linux.
This zero-runner pipeline removes hard dependencies on Windows and macOS CI runners.
Every step runs on standard `ubuntu-latest` or self-hosted Linux machines.

### 4.1 Linux-Only Toolchain Matrix

The table below lists legal, production-stable Linux tools for cross-compilation, linking, packaging, and signing.

| Target | Compiler and Linker | SDK or Stub Source | Packaging | Signing and Notarization |
| :--- | :--- | :--- | :--- | :--- |
| Windows x64/ARM64 GNU | `zig cc` (`-target *-windows-gnu`) | Bundled MinGW-w64 (zero SDK) | `.zip`, `wixl` `.msi`, `makensis` | `osslsigncode` (`Authenticode`) |
| Windows x64/ARM64 MSVC | `cargo-xwin`, `clang-cl`, `lld-link` | `xwin` (explicit MS EULA) | `.zip`, `wixl` `.msi`, `makensis` | `osslsigncode` (`Authenticode`) |
| macOS `arm64` / `x64` | `zig cc` (`-target *-macos`), `lld` | Built-in `libSystem` + `.tbd` stubs | `.tar.gz`, `.zip`, Homebrew tap | `rcodesign` (`apple-codesign`) |
| macOS Universal2 | `zig cc` slices + `llvm-lipo` | Built-in `libSystem` + `.tbd` stubs | `.tar.gz`, `.zip`, Homebrew tap | `rcodesign sign` + `notary-submit` |
| `iOS` ARM64 / Simulators | `zig cc` (`-target *-ios*`), `llvm-ar` | Freestanding C11 (zero SDK) | Static `.a` + C header `.h` | Signed by downstream `Xcode` app |

### 4.2 Legal, License, and Stability Boundaries

PRPL uses only legal, license-compliant, and production-stable release paths.
PRPL rejects legally grey SDK mirrors, unauthorized macOS VMs, and fragile unmaintained hacks.

#### 100% Legal and Production-Stable on Linux

- **Windows GNU (`zig cc`)**: Zig bundles open-source MinGW-w64 headers and import libraries. Linux builds produce PE32+ binaries with zero Microsoft SDK files.
- **macOS (`zig cc` + clean-room `.tbd`)**: Zig embeds `libSystem` definitions for `aarch64-macos` and `x86_64-macos`. Clean-room `libtapi` YAML `.tbd` stubs declare symbol names only, with zero Apple SDK files.
- **`iOS` static libraries**: `zig cc -target aarch64-ios -c` and `llvm-ar` emit freestanding C11 `.a` archives. Keeping the runtime free of Apple UI headers avoids `Xcode` dependencies on Linux.
- **Universal2 and packaging**: `llvm-lipo` (Apache-2.0 with LLVM Exception) merges Darwin slices cleanly. `wixl` (`msitools`), `makensis`, `.zip`, and `.tar.gz` are mature Linux packaging tools.
- **Signing and notarization**: `osslsigncode` signs PE and `.msi` files with RFC 3161 timestamps. `rcodesign` (`apple-codesign`, MPL-2.0) signs Mach-O binaries and calls Apple's official Notary REST API directly.
- **Go parity model**: Like Go `CGO_ENABLED=0` cross-builds, minimizing proprietary framework coupling enables clean single-host Linux releases.

#### Explicit License Boundaries and Disallowed Shortcuts

- **Windows MSVC (`xwin` / `cargo-xwin`)**: `xwin` fetches proprietary Microsoft CRT and Windows SDK packages from Microsoft servers. Operators must explicitly accept Microsoft's Visual Studio and SDK license terms (`XWIN_ACCEPT_LICENSE=1`). PRPL never commits, mirrors, or redistributes Microsoft SDK files.
- **Apple `Xcode` SDKs**: Apple's EULA restricts `Xcode` SDK use to Apple hardware and forbids redistribution. PRPL never uses third-party macOS SDK tarballs or `osxcross` SDK extracts in Linux CI. Targets needing proprietary Apple framework headers (`Metal`, `Security.framework`, `UIKit`) build on Apple-hosted `macos-*` runners.
- **Disallowed unstable hacks**: PRPL never uses unauthorized macOS VMs (`Docker-OSX`), fragile HFS+ `.dmg` hacks, or `darling` as a release gate. Linux macOS releases ship notarized `.tar.gz`/`.zip` archives and Homebrew formulas instead of hacked `.dmg` images.

### 4.3 End-to-End Linux Release Workflow

A single Linux release job produces every signed artifact and updates package managers.

1. **Compile targets**: Cross-compile Windows GNU/MSVC binaries, macOS `arm64`/`x64` slices, and `iOS` `.a` archives on Linux.
2. **Build Universal2**: Merge Darwin slices with `llvm-lipo -create <arm64> <x86_64> -output prpl-universal`.
3. **Package Windows**: Create portable `.zip` archives, compile `.msi` installers via GNOME `msitools` (`wixl`), or build `.exe` installers via `makensis`.
4. **Sign Windows**: Run `osslsigncode sign` with PKCS#12 or PKCS#11 HSM keys and RFC 3161 SHA-256 timestamps (`-tr`, `-tsa sha256`).
5. **Package macOS**: Package Universal2 and single-arch binaries into `.tar.gz` and `.zip` archives on Linux.
6. **Sign macOS**: Run `rcodesign sign --code-signature-flags runtime` with exported Developer ID `.p12` credentials from CI secrets.
7. **Notarize and staple macOS**: Submit `.zip` archives with `rcodesign notary-submit --api-key-path <json> --wait`. `rcodesign` uses Apple's official Notary REST API directly from Linux without `notarytool`.
8. **Publish Homebrew and `winget`**: Render `Formula/prpl.rb` and `winget` manifests on Linux with updated SHA-256 digests. Validate formulas using Linuxbrew (`brew audit --strict`) and push directly to the tap repository.
9. **Emit provenance**: Generate `SHA256SUMS.txt`, SLSA v1.0 provenance, and CycloneDX SBOM files on Linux.

### 4.4 Honest Verification Boundary

Linux runners verify binary structure, signatures, and most runtime logic without proprietary VMs.
Some kernel, security, and GPU paths still need optional native hardware checks.

| Verification Layer | Verified 100% on Linux | Needs Optional Native Runner |
| :--- | :--- | :--- |
| Binary format and ABI | `llvm-readobj`, `llvm-objdump`, PE/Mach-O headers, Universal2 fat magic, import tables | Native loader edge cases |
| Code signatures | `osslsigncode verify`, `rcodesign verify`, Hardened Runtime flags, Notary API receipts | Windows SmartScreen and macOS `spctl --assess` |
| Windows execution | `wine64` (and `box64` on ARM64 Linux) CLI smoke tests | IOCP high-load scaling, AppContainer, Schannel, DX12 |
| Apple execution | Static Mach-O/ABI checks, C11 sanitizers, and QEMU cross-ISA parity | Apple Silicon `PAC`/`x18`, `kqueue`, `sandbox-exec`, Metal |
| Mobile linking | `aarch64-apple-ios` static `.a` symbol and archive checks | `Xcode` app linking and `iOS` device/simulator tests |

- **Wine and Box64**: `wine64` runs cross-compiled Windows x64 CLI binaries directly on `ubuntu-latest`. ARM64 Linux hosts pair `box64` with `wine64` for x64 smoke checks.
- **No experimental macOS emulators**: `darling` is unstable for headless CI and needs privileged kernel setup. PRPL relies on static Mach-O verification on Linux plus optional native Apple-hosted smoke runners.
- **Release policy**: Linux CI gates every commit and release build. Optional native Windows and macOS runners execute hardware smoke suites before major releases.

## 4.5 Zero-Dollar OSS Release Tier

PRPL ships full multi-platform open-source releases at zero infrastructure cost before paid enterprise code-signing certificates are needed.

- **Local zero-cost cross-builds**: `scripts/cross_release.sh` builds all eight zero-SDK `zig cc` targets plus `SHA256SUMS.txt` on Linux. It also supports `docker buildx` multi-arch OCI builds (`linux/amd64,linux/arm64`).
- **On-demand free GitHub Actions**: `.github/workflows/cross-release.yml` runs only on `workflow_dispatch` and never on `push` or `pull_request`. It uses free public runners (`ubuntu-latest`, `ubuntu-24.04-arm`, `macos-14`, `windows-latest`).
- **Ad-hoc Mach-O signing**: Apple Silicon builds receive ad-hoc signatures (`codesign --force --sign -`). Binaries run locally without a paid Apple Developer certificate.
- **Zero-cost distribution**: Linux and macOS users install via `install.sh`, Homebrew, or Snap. Windows users install via Scoop, Winget, or `install.ps1`.
- **Automated manifest rendering**: `scripts/render_package_manifests.py` renders all package manifests from `SHA256SUMS.txt`. `scripts/cross_release.sh manifests` and `.github/workflows/cross-release.yml` invoke it automatically.
- **Cryptographic provenance**: Every release generates `SHA256SUMS.txt` and free GitHub Artifact Attestations (`actions/attest-build-provenance`), verifiable offline with `gh attestation verify`.

| Channel | Platform | Manifest Path | Install Command |
| :--- | :--- | :--- | :--- |
| Homebrew Tap | macOS (ARM64/x64), Linux (ARM64/x64) | `Formula/prpl.rb` | `brew tap thecharge/prpl-lang https://github.com/thecharge/prpl-lang.git && brew install thecharge/prpl-lang/prpl` |
| Scoop Bucket | Windows x64 | `bucket/prpl.json` | `scoop bucket add prpl https://github.com/thecharge/prpl-lang && scoop install prpl/prpl` |
| Winget | Windows x64 | `packaging/winget/thecharge.prpl.yaml` | `winget install thecharge.prpl` |
| PowerShell | Windows x64 | `packaging/windows/install.ps1` | `irm https://raw.githubusercontent.com/thecharge/prpl-lang/main/packaging/windows/install.ps1 \| iex` |
| Snap | Linux (`amd64`, `arm64`) | `packaging/snap/snapcraft.yaml` | `snap install prpl --classic` |
| Shell Installer | Linux, macOS | `install.sh` | `curl -fsSL https://raw.githubusercontent.com/thecharge/prpl-lang/main/install.sh \| sh` |

## 5. Verification and Delivery Plan

All cross-compilation milestones are tracked as atomic tasks in `openspec/changes/deliver-prpl-beta/tasks.md`.

- `tests/hooks/test_cross_targets.py` compiles a pure PRPL program across all supported `zig cc` targets. It verifies exact ELF32/ELF64, PE32+, and Mach-O 64-bit headers plus negative-control rejection.
- Tasks `A5-487` through `A5-493` deliver Windows toolchains, IOCP, Win32 stdlib, AppContainer, GPU, and CI packaging.
- Tasks `A5-494` through `A5-500` deliver Apple toolchains, `kqueue`, Darwin stdlib, MSL, Universal2 signing, and CI packaging.
- Every task requires positive, negative, and recovery verification against a real candidate binary.
