# PRPL STRIDE Threat Model

This document lists the core security threats against the PRPL compiler, package manager, runtime, and web tools.
Every control maps to an automated gate in local hooks or verification scripts.
The security runner generates its [test index](../guides/security-regression-tests.md) after every case passes.

## 1. Spoofing

- **Threat:** An attacker publishes a fake package or tampers with git history.
- **Control:** `prpl.lock` pins exact commit SHAs, SHA-256 tree hashes, and publisher signatures (`E033`).
- **Control:** `prpl publish` requires a clean git tree, approved release branch, and verified author signing (`E050`).
- VS Code takes compiler overrides from user settings. Both the language server and debugger use the same resolver.
- Native builds skip relative PATH entries and tools inside the current package. This includes version probes.

## 2. Tampering

- **Threat:** A compromised dependency adds hidden capabilities, copyleft code, or silent breaking changes.
- **Control:** `pkg.toml` checks transitive `[licenses]` allowlists (`E052`), capability attenuation (`E015`), and `[memory]` contracts (`E049`).
- **Control:** `prpl version` proves SemVer bumps from the typed API surface (`E051`).
- Packaging compares two local builds and checks the archived compiler against their digest before installation.
- Release compilers receive a fresh environment with fixed tool directories. Packaging disables PRPL's native binary cache.
- Release checks reject inherited compiler wrappers, compiler paths, and target linker overrides.
- These controls trust the host, installed toolchains, repository configuration, and user settings.
- Reproducing the build on another host remains optional.

## 3. Repudiation

- **Threat:** A developer bypasses security or mutation gates without an audit trail.
- **Control:** Every escape hatch, license exception, mutation skip, and package freeze requires a written reason.
- **Control:** `prpl sec` lists every hatch, freeze, and exception in one audit report.
- **Control:** Secrets (`E035`) and weak crypto (`E036`) allow zero escape hatches.

## 4. Information Disclosure

- **Threat:** Secrets leak into git commits or spill from RAM to disk swap files.
- **Control:** Gitleaks blocks staged secrets in `.githooks/pre-commit`.
- **Control:** Packages with `spill_policy = "forbid"` never spill to disk and wipe memory on scope exit.
- **Control:** Taint tracking (`E016`) stops untrusted input from reaching SQL, shell, file, or HTML sinks.

## 5. Denial of Service

- **Threat:** Malicious `.prpl` source or a compile-time `@decorator` triggers infinite loops or memory exhaustion.
- **Control:** The lexer, parser, and monomorphizer enforce strict depth and size bounds.
- **Control:** Compile-time `@decorator` code runs in a capability-free, step-bounded, memory-bounded sandbox.
- **Control:** Continuous grammar-aware fuzzing (`cargo-fuzz`) tests parser and checker crash resistance.

## 6. Elevation of Privilege

- **Threat:** Native code, FFI calls, or web IDE jobs escape their declared permissions.
- **Control:** Linux binaries enforce `[capabilities]` at startup with Landlock LSM and seccomp-bpf.
- **Control:** The Docker web IDE runs as non-root user 10001 with read-only files and no internet.
- **Control:** The client-side WASM demo runs inside the browser sandbox with no host access.
