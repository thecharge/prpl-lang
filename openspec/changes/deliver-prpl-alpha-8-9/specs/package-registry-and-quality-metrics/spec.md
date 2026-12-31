## ADDED Requirements

### Requirement: Cryptographic signature and archive digest verification on lock and fetch
`prpl lock`, `prpl lock --frozen`, and registry fetchers (`crates/prpl-pkg/src/fetch.rs`, `crates/prpl-cli/src/commands_pkg_ops.rs`) SHALL fetch and cryptographically verify `signature.json` (Ed25519 signature over the canonical `prpl-release-v2` payload binding `archive_sha256`, `tree_sha256`, `api_sha256`, and `sbom_sha256`) against pinned trust-root public keys whenever a registry enforces signatures or `signature.json` is present, verify `archive_sha256` before extracting `artifact.tar.gz`, and record verified provenance metadata in `prpl.lock` on first lock.

#### Scenario: Tampered archive or forged signature is rejected on first lock
- **WHEN** a package published with `prpl publish --require-signature` has its `artifact.tar.gz` or `signature.json` modified in the registry before the consumer runs `prpl lock`
- **THEN** `prpl lock` fails closed with `E033`, writes no lockfile entry, and refuses to populate the local dependency cache

#### Scenario: Valid signed package records verified provenance in prpl.lock
- **WHEN** a consumer runs `prpl lock` against a registry containing a validly signed `artifact.tar.gz` and `signature.json` matching a pinned trust-root key
- **THEN** `prpl lock` verifies both `archive_sha256` and the Ed25519 signature, writes the verified provenance record into `prpl.lock`, and `prpl lock --frozen` succeeds offline

### Requirement: Audited `[[freeze]]` enforcement across lock, check, and sec
`prpl lock`, `prpl lock --upgrade`, `prpl check`, and `prpl sec` (`crates/prpl-cli/src/commands_pkg_ops.rs`, `crates/prpl-pkg/src/graph_check.rs`, `crates/prpl-cli/src/package_check.rs`, `crates/prpl-cli/src/commands_core.rs`) MUST wire `collect_freezes`, `resolve_mvs`, and `upgrade_lockfile` to enforce audited `[[freeze]]` pins, block version upgrades or conflicting constraints on frozen packages with `E053`, validate plain-English freeze reasons, and emit `W004` when a frozen dependency blocks an available security-fix release.

#### Scenario: Frozen package blocks upgrade and fails check on drift
- **WHEN** `pkg.toml` declares `[[freeze]]` pinning `tls@1` to `1.4.2` with an audited reason and a newer `1.4.3` version exists or `prpl.lock` drifts to `1.4.3`
- **THEN** `prpl lock --upgrade` refuses to upgrade `tls@1` past `1.4.2` (emitting `W004` if `1.4.3` is a security fix), and `prpl check` / `prpl sec` emit `E053` if the locked or resolved version violates the freeze pin

### Requirement: Shell-interpreter taint sink detection and Level 3 non-disableable taint policy
`crates/prpl-check/src/compliance/security.rs` SHALL classify `os.run` calls whose executable is a shell interpreter (`sh`, `bash`, `dash`, `zsh`, `ksh`, `fish`, `/bin/sh`, `/usr/bin/env`, `cmd`, `cmd.exe`, `powershell`, `pwsh`, or path-prefixed equivalents) with command-execution flags (`-c`, `-lc`, `/c`, `/k`, `-Command`, `-EncodedCommand`) as `TAINT_SHELL` sinks (`E016`) rather than unconditionally sanitizing `os.run`; furthermore, `taint = "off"` MUST be rejected with `E050` at compliance Level 3 and under `--strict`.

#### Scenario: Tainted input passed to os.run shell interpreter triggers E016
- **WHEN** tainted input from `http.get`, `env`, or `read_line` flows into `os.run("sh", ["-c", "echo {name}"])` or `os.run("powershell", ["-Command", cmd])`
- **THEN** `prpl check` and `prpl sec` reject the program with `E016` identifying the shell-interpreter command injection sink

#### Scenario: Level 3 and --strict reject taint = "off"
- **WHEN** a Level 3 manifest declares `[compliance] taint = "off"` or a user runs `prpl check --strict` against a manifest with `taint = "off"`
- **THEN** manifest validation fails closed with `E050`, matching the non-disableable policy enforced for `weak_crypto`

### Requirement: Packaging, local registry, embedded docs, capability, license, and cache-tamper correctness
The PRPL toolchain SHALL remediate the six packaging and boards defects:
1. `prpl publish` (`crates/prpl-cli/src/commands_dev.rs`, `crates/prpl-config/src/manifest.rs`) MUST NOT fail with `test failed on supported backend 'auto'` when `[memory]` is omitted in `pkg.toml`.
2. Local directory registries (`[registries] local = "../registry"`) in `crates/prpl-pkg/src/fetch.rs` MUST extract `artifact.tar.gz` atomically into the dependency cache (matching the exact layout produced by `prpl publish --registry <dir>`) rather than expecting an unpacked `pkg.toml` in the registry directory.
3. `docs/guides/embedded-and-boards.md` and `docs/skills/prpl-embedded-mcu/SKILL.md` MUST match the actual `boards/*.toml` and `pkg.toml` schemas (`stack_bytes`, `[pins]`, `[ports.*]`, `arch` + `mcu`, `spill_policy = "deny"`, `supported = [..., "fixed_slab"]`, valid board file paths) and list `rp2350` and `nrf52840`.
4. Attenuated capability denials (`crates/prpl-pkg/src/permissions.rs`, `crates/prpl-diag/src/imports.rs`) MUST name both the restricting parent package and the requesting dependency (`"<app> does not allow <cap>, and <dep> needs it"`) when the dependency declares the capability in its own manifest.
5. `[licenses.exceptions]` (`crates/prpl-pkg/src/licenses.rs`) MUST match both major-qualified (`song@1`) and bare (`song`) package names unambiguously, and emit a diagnostic when a declared exception matches no dependency.
6. `prpl run` (`crates/prpl-pkg/src/graph_check.rs`, `crates/prpl-pkg/src/bundle.rs`, `crates/prpl-cli/src/package_check.rs`) MUST verify `prpl.lock` cache integrity (`E033`) before falling back to `E002` (`cannot resolve package`).

#### Scenario: Publish and consume from local directory registry without [memory]
- **WHEN** a package omits `[memory]` in `pkg.toml`, runs `prpl publish --registry ../registry`, and a consumer declares `[registries] local = "../registry"` and runs `prpl lock` and `prpl run`
- **THEN** `prpl publish` passes all concrete backend tests without failing on `'auto'`, and `prpl lock` / `prpl run` extract `artifact.tar.gz` cleanly with zero `E050` errors

#### Scenario: Capability denial, bare license exception, and tampered cache emit accurate diagnostics
- **WHEN** `<app>` omits `net = true` while `<dep>` declares `net = true`; a license exception specifies `package = "song"`; and a cached dependency file is tampered before `prpl run`
- **THEN** capability denial reports `"<app> does not allow net, and <dep> needs it"`, the `song` exception applies to `song@1`, and `prpl run` reports `E033` instead of `"cannot resolve package"`

### Requirement: Unified Public, Private, and Local/Air-Gapped Registry Protocol
`crates/prpl-pkg/` and `crates/prpl-cli/` SHALL implement a unified registry protocol covering three registry modes with identical artifact layout (`<name>/<version>/artifact.tar.gz`, `signature.json`, `surface.json`, `sbom.cdx.json`):
- **Public registries:** HTTPS sparse index + signed `artifact.tar.gz` + `signature.json` + pinned Ed25519 trust-root public keys + optional Sigstore/Rekor transparency log verification.
- **Private registries:** HTTPS with environment-variable or OS-keyring bearer tokens, mTLS client certificates (`tls_cert_env`/`tls_key_env`/`tls_ca_env`), scoped `@org/pkg` registry routing, private org signing keyrings, and strict prohibition of raw tokens or `userinfo@` URLs in `pkg.toml` or `prpl.lock` (`E050`).
- **Local directory and air-gapped mirror registries:** Directory-backed registries and `[mirrors]` URL rewrites consuming the exact `artifact.tar.gz` + `signature.json` bundle written by `prpl publish --registry <dir>` with full offline (`--offline`) support.

#### Scenario: Private scoped dependency resolves with env bearer token and private org keyring
- **WHEN** a manifest declares `@acme/crypto = { version = "1.2.0" }` routed to `[registries.acme]` with `token_env = "ACME_REG_TOKEN"` and a pinned org public key
- **THEN** `prpl lock` authenticates over HTTPS using `ACME_REG_TOKEN` without persisting the token in `prpl.lock` or logs, verifies `signature.json` against the org public key, and extracts the verified tarball atomically

### Requirement: Built-In Code Quality, Formatting, and Complexity Metrics Engine
PRPL SHALL provide a zero-external-tool built-in code quality and metrics engine (`prpl quality` / `prpl check --metrics`) powered by the `prpl-query` hypergraph, computing and enforcing:
- **Complexity & Debt:** SonarQube-spec Cognitive Complexity (nesting-weighted, distinct from Cyclomatic Complexity), Cyclomatic Complexity, Max Nesting Depth, Halstead volume/effort & Maintainability Index, and SQALE Technical Debt Ratio (remediation minutes and A–E maintainability rating).
- **Duplication, Dead Code & Safety Density:** HyperVec Type 1–3 code duplication percentage, `knip`-style dead-code / unused-export / unused-dependency detection, and `cargo-geiger`-style `unsafe` / escape-hatch (`@allow_unsafe`, `@allow_mutation`, FFI) density per package and transitive dependency.
- **Architecture & Canonical Hygiene:** `dependency-cruiser`-style declarative architectural layer rules (`[quality.architecture]` allow/deny edges) + cycle detection, and `Biome`/`Clippy`/`gofmt`/`ocamlformat`-grade canonical formatting (`prpl fmt --check`) and pedantic lints (`prpl lint`).

#### Scenario: Quality engine computes distinct cognitive and cyclomatic complexity plus SQALE rating
- **WHEN** `prpl quality --format json` runs on a workspace containing nested control flow, duplicated functions, unused exports, and a forbidden layer import
- **THEN** the engine reports distinct Cognitive vs. Cyclomatic Complexity per function, SQALE debt minutes and A–E rating, HyperVec clone duplication %, unused exports, escape-hatch density, and the exact architectural layer violation without invoking any external linter

### Requirement: Built-In Security, Supply-Chain, and SemVer Breaking-Change Analysis
`prpl quality` and `prpl audit` SHALL unify taint analysis (including shell-interpreter sinks), secret scanning, weak-crypto detection, `cargo-deny`/`govulncheck`-style license/advisory/ban/`[[freeze]]` enforcement, and `cargo-semver-checks`-style API breaking-change detection comparing the current package API surface against a baseline `surface.json`.

#### Scenario: Breaking exported signature fails SemVer quality gate
- **WHEN** a package removes an exported function or narrows a parameter type while bumping only a minor or patch version and runs `prpl quality --semver-baseline <surface.json>`
- **THEN** the engine reports a breaking-change violation identifying the exact exported symbol and required major version bump

### Requirement: Hard-Rule `[quality]` Gate Profiles and Machine-Readable Scorecards
`pkg.toml` SHALL support a `[quality]` configuration table (`profile = "standard" | "strict" | "enterprise" | "safety"` plus per-metric threshold overrides) that drives a fail-closed CI gate (`prpl quality --gate`) and emits deterministic SARIF 2.1.0 (`--format sarif`), JSON (`--format json`), and self-contained HTML (`--format html`) scorecards.

#### Scenario: Enterprise quality gate fails closed and emits SARIF 2.1.0
- **WHEN** a workspace configures `[quality] profile = "enterprise"` and exceeds the configured Cognitive Complexity, SQALE rating, or duplication threshold
- **THEN** `prpl quality --gate --format sarif` exits non-zero and writes a valid SARIF 2.1.0 report containing every failing rule ID, file span, metric value, and threshold
