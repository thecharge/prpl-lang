# Specification: Package And Toolchain Ecosystem

## Purpose

Define how developers build, resolve, test, and distribute PRPL packages.

## Requirements

### Requirement: Unified single-binary prpl CLI and verified multi-platform distribution
The toolchain SHALL ship as a single statically linked `prpl` binary (`crates/prpl-cli`) implementing every normative command (`S-TOOL-1..6`, `R-TOOL-1..11`): `build`, `run`, `test`, `prove`, `check`, `fix`, `ast`, `fmt`, `sec`, `doc`, `mutate`, `shake`, `sig`, `profile`, `lock`, `version`, `publish`, `resume`, `learn`, `lsp`, `repl`, and `help`, plus shell completion generation (`bash`, `zsh`, `fish`, `powershell`). v1.0 releases SHALL publish Cosign-signed native archives, checksum manifests, installer packages (Homebrew, Debian/APT, Winget, and verified install script), and an official minimal OCI toolchain image.

#### Scenario: Machine-actionable diagnostics and automated fixes
- **WHEN** a developer or AI model runs `prpl check --json` on code with an immutable assignment (`E003`) or formatting drift
- **THEN** `prpl check --json` outputs diagnostics containing `code`, `file`, `line`, `message`, `why`, `fix`, and `patch`, and `prpl fix` applies the patches cleanly

#### Scenario: Deterministic exit codes across all commands
- **WHEN** `prpl run` or a compiled binary terminates normally, via `exit "msg"`, via fault (`F001`–`F009`), via compile error, or via internal checker bug
- **THEN** it exits with code `0`, `1`, `2`, `3`, or `4` respectively (`S-TOOL-1`, `S-CNF-5`)

#### Scenario: Signed toolchain binary installs cleanly without host Python or Z3
- **WHEN** a user installs the v1.0 `prpl` binary on a fresh Linux, macOS, or Windows host without Python or system Z3 installed
- **THEN** Cosign signature verification passes and `prpl run`, `prpl build`, `prpl test`, `prpl prove`, and `prpl doc` all execute self-contained

### Requirement: Complete standard library and built-ins across targets
The toolchain SHALL provide `crates/prpl-stdlib` implementing all 39 built-in functions (38 Appendix A functions: `print`, `read`, `read_line`, `write`, `write_csv`, `open`, `create`, `close`, `abs`, `sqrt`, `round`, `floor`, `min`, `max`, `div`, `float`, `int`, `len`, `sum`, `mean`, `map`, `filter`, `take`, `collect`, `first`, `sort`, `upper`, `lower`, `range`, `is_ok`, `assert`, `any`, `assume`, `env`, `now`, `now_ms`, `sleep`, `sizeof`, `offsetof`, `alloc_bytes`, `matmul`, plus `byte_len` for UTF-8 byte counts) and all 22 `std/*` modules (`std/http`, `std/db`, `std/board`, `std/bits` including full bitwise `and`/`or`/`xor`/`not`/`shl`/`shr`/`rotl`/`rotr`/`popcount`/`clz`/`ctz` alongside wrapping arithmetic, `std/gpu`, `std/os`, `std/fs`, `std/html`, `std/once`, `std/csv`, `std/json`, `std/stats`, `std/text`, `std/map`, `std/set`, `std/buf` providing region-allocated O(1)-append `Buf<T>` & `ByteBuf` with zero-copy `buf.freeze`, `std/testing`, `std/mem`, `std/queue`, `std/pool`, `std/probe`, `std/meta`) with deterministic insertion-ordered `Map<K, V>` and `Set<T>` (`S-PER-3`), identical typed signatures, taint source/sink/sanitizer annotations (`S-SEC-1..4`), and capability requirements (`S-PKG-27`) across VM, Native, WASM, and `no_std` Embedded profiles.

#### Scenario: Unsupported std module rejected statically on embedded target
- **WHEN** a program importing `std/http` or `std/os` builds with `--profile embedded`
- **THEN** the compiler rejects the build statically with a clear target-capability diagnostic before code generation

#### Scenario: Standard library parity across VM and compiled binaries
- **WHEN** conformance tests exercise every built-in function and every `std/*` module
- **THEN** `prpl-vm`, C11 native binaries, Cranelift JIT, and WASI builds produce identical outputs and error variants

### Requirement: Deterministic MVS package manager, workspaces, and capability inheritance
The package manager SHALL implement folder-based packages (`S-PKG-1..11`), major-version package identities allowing side-by-side major versions (`S-PKG-12..14`), Minimal Version Selection (`S-PKG-15`), deterministic `prpl.lock` with SHA-256 tree hashes (`S-PKG-16..17`, `E033`), registry/git/path sources and private registries (`S-PKG-18..19`), workspace monorepos with shared lockfiles and non-loosening compliance inheritance (`S-PKG-22..25`), capability attenuation (`S-PKG-28`), and SemVer breaking-change signature verification on `prpl publish` (`S-PKG-20`, `S-PKG-21`).

#### Scenario: Lockfile hash mismatch blocks build
- **WHEN** a cached dependency file differs from its SHA-256 recorded in `prpl.lock`
- **THEN** `prpl build` and `prpl run` abort immediately with error `E033`

#### Scenario: Breaking public API change blocked on minor publish
- **WHEN** `prpl publish` detects a removed or incompatibly altered `export` signature without a major version bump
- **THEN** `prpl publish` fails and instructs the author to increment the major version

### Requirement: Rich package manifest metadata, git branch/release support, versioning, and authorship
Every publishable `pkg.toml` SHALL support and validate structured package metadata covering identity, versioning, git & release provenance, descriptions, licensing, and authorship:
- **Versions & compatibility**: strict SemVer 2.0.0 (`version`), supported PRPL spec range (`prpl`), optional deprecation notice (`deprecated`), and prerelease resolution rules.
- **Git & release dependencies**: git dependencies supporting HTTPS/SSH URLs with explicit `branch` (e.g. `branch = "main"` or `"release/2.x"`), `tag`, `rev`, or signed `release` (e.g. `release = "v2.1.0"`, `"latest-stable"`, or `"rc"`), all composable with monorepo `subdir` and pinned to exact immutable commit SHA, release artifact hash, and `tree_sha256` in `prpl.lock`.
- **Package release & branch policies (`[release]` in `pkg.toml`)**: configurable `default_branch`, `release_branches` (e.g. `["main", "release/*"]` for LTS/backports), `prerelease_branches` (e.g. `["next", "dev"]`), `channels` (`stable`/`rc`/`beta`/`alpha`), `tag_format` (`v{version}` or `{name}@v{version}`), `auto_version` mode, `changelog` path, and `sign_tags = true`; `prpl version --auto` and `prpl publish` SHALL enforce branch-to-channel policy and stamp `repository`, `homepage`, and `git_rev` from a clean working tree.
- **Descriptions, licensing & ownership**: plain-English `description` (<=20 words per sentence, matching `S-DOC-3`), `readme`, explicit `owner` (individual, team, or organization entity), strict SPDX `license`, optional `license_file` (verified present in the package tree), `keywords`, and `categories`.
- **Authorship & cryptographic identity**: structured `authors` (`name`, `email`, optional `url` and `role` such as `owner`/`creator`/`maintainer`/`contributor`) and `maintainers`, optional publisher signing identity (Sigstore OIDC / SSH / GPG) recorded in registry metadata and exported into CycloneDX SBOM supplier/author fields.
Missing or invalid required publish metadata or publishing a channel from an unauthorized branch SHALL emit error `E050`.

#### Scenario: Git branch and release dependencies pinned deterministically in prpl.lock
- **WHEN** a package declares `geo = { git = "https://example.org/mono.git", branch = "release/2.x", subdir = "libs/geo" }` or `ui = { git = "https://example.org/ui.git", release = "latest-stable" }`
- **THEN** `prpl lock` resolves the exact commit SHA and release asset digest, records them with `subdir` and `tree_sha256` in `prpl.lock`, and subsequent `--frozen` builds verify exact hashes offline without moving the branch head

#### Scenario: Stable release blocked from unauthorized feature branch or dirty git tree
- **WHEN** a developer runs `prpl publish` or `prpl version --auto` for a stable release from a branch outside `[release] release_branches` or with missing metadata / uncommitted changes
- **THEN** the command fails with error `E050` naming the branch policy or metadata violation

### Requirement: Package license allowances, transitive license enforcement, and attribution export
PRPL's package manager SHALL support a `[licenses]` table in `pkg.toml` (and non-loosening `[workspace.licenses]` in workspaces) defining `allow` (permitted SPDX expressions), `deny` (prohibited SPDX expressions), `allow_unlicensed` (default `false`), and audited `exceptions` (each requiring `package`, `license`, and a mandatory plain-English `reason`). During `prpl lock`, `prpl check`, `prpl build`, and `prpl publish`, the compiler SHALL verify the SPDX license of every direct and transitive dependency against the active `[licenses]` policy, record each dependency's verified `license` and `owner` in `prpl.lock`, emit error `E052` on any disallowed or missing license (naming the dependency chain and license), and generate deterministic `THIRD_PARTY_LICENSES.txt` attribution notices and CycloneDX SBOM license/owner entries.

#### Scenario: Transitive copyleft or unlicensed dependency blocked statically
- **WHEN** an application configures `[licenses] allow = ["MIT", "Apache-2.0"]` and `allow_unlicensed = false` and a transitive dependency declares `GPL-3.0-only` or omits `license`
- **THEN** `prpl lock`, `prpl check`, and `prpl build` fail with error `E052` naming the dependency chain, its license, and the exact fix

#### Scenario: Audited exception permits specific dependency and exports attribution
- **WHEN** `pkg.toml` declares an explicit `[licenses]` exception with a reason for a dependency and builds with `--sbom`
- **THEN** the build succeeds, records the exception in `prpl sec`, and exports the dependency's owner, license, and reason into `THIRD_PARTY_LICENSES.txt` and the CycloneDX SBOM

### Requirement: Complete deterministic package locking and offline frozen builds
`prpl.lock` SHALL use a canonical, versioned (`lockfile_version = 1`), deterministic TOML schema recording the root/workspace packages (including `version` and exported `api_sha256`) and every transitive dependency's `identity`, exact `version`, `source` (registry URL, git URL + exact commit SHA + `subdir`, or path), `tree_sha256`, `artifact_sha256`, cryptographic publisher `signature`/`provenance`, effective attenuated `capabilities`, resolved `memory_contract`, and dependency graph edges. The CLI SHALL provide:
- `prpl lock`: deterministically computes MVS resolution, updates `prpl.lock`, and reports a structured diff highlighting added/upgraded/removed packages, capability expansions, and memory-contract changes.
- `prpl lock --check`: verifies `prpl.lock` is up to date with `pkg.toml` and all cached hashes match without writing disk (`E033` on staleness or tamper).
- `prpl build --frozen` (default under `--ci` and `--release`): prohibits network access and lockfile mutation, failing with `E033` if any dependency is unlocked, missing, or hash-mismatched.
- `prpl lock --upgrade [pkg]`: explicitly advances locked minimums within the same major identity (or across major versions only with `--major`), flagging any capability or memory-contract change.

#### Scenario: Frozen CI build rejects stale or tampered lockfile without network access
- **WHEN** `prpl build --frozen` runs after `pkg.toml` added a dependency not yet in `prpl.lock` or after a cached dependency file was altered
- **THEN** the build performs zero network requests, leaves `prpl.lock` untouched, and fails with error `E033`

#### Scenario: Lock upgrade highlights new dependency capability or memory-contract shift
- **WHEN** `prpl lock --upgrade` resolves a newer version of a dependency that added a new capability or changed `[memory] zero_storage_safe`
- **THEN** `prpl lock` surfaces the capability and memory-contract diff explicitly and blocks unsafe upgrades if they violate `pkg.toml` attenuation or `E049` contracts

### Requirement: Audited per-package version freezing with mandatory reason
Packages and workspaces SHALL support freezing specific direct or transitive dependencies to an exact version with a mandatory plain-English `reason` (≤20 words/sentence), either inline (`tls = { version = "1.4.2", freeze = true, reason = "..." }`) or via `[[freeze]]` / `[workspace.freeze]` entries (`package = "tls@1"`, `version = "1.4.2"`, `reason = "..."`, optional `issue`):
- A freeze without a non-empty plain-English `reason` SHALL fail statically with error `E053`.
- If MVS encounters any direct or transitive requirement strictly higher than the frozen version, `prpl lock`, `prpl check`, and `prpl build` SHALL fail with error `E053` naming the frozen package, its reason, and the conflicting importer.
- `prpl lock --upgrade` SHALL never upgrade a frozen package (unless explicitly unpinned by removing the freeze), SHALL report its frozen version and reason, and SHALL emit warning `W004` when a newer security-advisory fix exists above the frozen version.
- Every active freeze (`frozen = true`, `freeze_reason`) SHALL be recorded in `prpl.lock`, audited in `prpl sec`, and exported into the CycloneDX SBOM.

#### Scenario: Frozen transitive package stays pinned during upgrade and surfaces reason
- **WHEN** `pkg.toml` declares `[[freeze]]` for `tls@1` at `1.4.2` with a valid reason and the developer runs `prpl lock --upgrade`
- **THEN** `prpl lock` keeps `tls@1` pinned at `1.4.2` in `prpl.lock`, prints the freeze reason, emits `W004` if a security fix exists in `1.4.3+`, and lists the freeze in `prpl sec`

#### Scenario: Freeze without reason or conflicting MVS minimum rejected with E053
- **WHEN** a package freezes `tls@1` without a reason or another dependency requires `tls >= 1.5.0` while `tls@1` is frozen at `1.4.2`
- **THEN** `prpl lock` and `prpl check` fail with error `E053` naming the missing reason or the exact conflicting dependency chain

### Requirement: Compiler-verified automatic semantic versioning for packages and programs
The toolchain SHALL provide `prpl version` (`--explain`, `--auto`, `--pre <channel>`, `--json`) to compute exact SemVer 2.0.0 version bumps for both libraries and compiled programs by taking the strictest bump of (a) **compiler semantic surface diff** against the last git tag / published baseline and (b) **Conventional Commit intent**:
- **MAJOR bump** (or `0.Y+1.0` pre-1.0) SHALL be required on any breaking change: removed/renamed `export`, incompatible param/return/type change, narrowed input limit, widened returned error union, changed `@pack`/`@align` layout, breaking `@stage` RPC or CLI schema change, added required `[capabilities]`, removed `[memory] supported` backend, or weakening `zero_storage_safe`/`spill_policy`.
- **MINOR bump** SHALL be applied for backward-compatible additions (new `export`, optional parameter with default, widened input limit, narrowed error union, added supported memory backend, or `feat:` commit).
- **PATCH bump** SHALL be applied for internal fixes/optimizations with unchanged `api_sha256`, capabilities, and memory contract (or `fix:`/`perf:` commit).
- Attempting to force a version lower than the compiler-proven minimum bump SHALL fail with error `E051`.
- `prpl version --auto` SHALL verify a clean git tree, passing tests, valid `prpl.lock`, and clean `prpl doc --readme --check`; atomically update `pkg.toml` (and workspace member references), refresh `prpl.lock`, generate/update `CHANGELOG.md` conforming to ASD-STE100 / ISO 24495-1 (≤20 words/sentence), create a signed git tag (`vX.Y.Z` or `<pkg>@vX.Y.Z`), and embed exact `version`, `git_rev`, and `lock_sha256` into compiled binaries (accessible via `std/meta` and OpenTelemetry `service.version`).

#### Scenario: Sneaky breaking change forces MAJOR bump and blocks under-bump
- **WHEN** a commit labeled `fix: tighten parser` narrows an exported parameter limit or adds `net = true` to `[capabilities]` and the developer runs `prpl version --auto` or attempts `--set patch`
- **THEN** `prpl version --explain` / `--auto` computes a MAJOR bump explaining the exact breaking diff, and forcing `--set patch` fails with error `E051`

#### Scenario: Automated workspace release updates manifests, lockfile, changelog, tag, and binary metadata
- **WHEN** `prpl version --auto` runs on a clean workspace with passing tests and a backward-compatible new `export fn`
- **THEN** `prpl` bumps the package's MINOR version in `pkg.toml`, updates dependent workspace constraints and `prpl.lock`, writes a ≤20-word-per-sentence `CHANGELOG.md` entry, creates a signed git tag, and embeds the new version, `git_rev`, and `lock_sha256` into compiled binaries and OpenTelemetry spans

### Requirement: Package-level memory approach contracts and backend compatibility handling
Packages SHALL be able to distinguish, declare, and enforce their own memory approach contracts in `pkg.toml` under `[memory]` without breaking whole-program control (`S-MEM-11`) or zero-copy cross-package ABI (`S-MEM-12`):
- `preferred`: advisory backend hint (`"tree"`, `"slab"`, `"auto"`, `"fixed_slab"`); overriding it in `cluster.toml` emits warning `W002` (`S-SET-4`).
- `supported`: explicit list of compatible backends (default `["tree", "slab", "auto"]`); assigning a backend outside `supported` in `cluster.toml` emits compile error `E049`.
- `zero_storage_safe`: boolean declaring whether the package satisfies `S-MEM-20` (bounded memory / `mem.limit` around growable work); importing a `zero_storage_safe = false` package into a `spill = "none"` app without explicit `mem.limit` wrapping emits error `E049`.
- `spill_policy`: `"allow"` (default), `"forbid"` (regions of this package MUST NEVER spill to disk and MUST be zeroed on scope free—e.g., cryptographic/secret packages), or `"pin_only"`.
- `pointer_bits`: `32`, `64`, or `"any"` declaring required slot-addressing width (`S-MEM-13`).
- `isolation`: `"shared_owner_table"` (default zero-copy `S-MEM-12`) or `"isolated_arena"` (package-private arena/slab pool with explicit ownership transfer at package boundaries).
`prpl test` and `prpl publish` SHALL execute package tests across every backend in `supported` (and both spill modes when `zero_storage_safe = true`), and `prpl sig` / registry indexes SHALL surface the package's memory contract badges.

#### Scenario: Incompatible memory backend assignment rejected statically
- **WHEN** an embedded-only package declares `[memory] supported = ["fixed_slab"]` and an application's `cluster.toml` assigns `backend = "tree"` to it
- **THEN** `prpl check` and `prpl build` fail with error `E049` explaining the supported backends

#### Scenario: Secret-handling package forbids disk spill even under app-wide disk spill
- **WHEN** a cryptography package declares `[memory] spill_policy = "forbid"` and is imported by an application with `cluster.toml` setting `spill = "disk"`
- **THEN** compilation succeeds, the package's regions are marked non-spillable (`NO_SPILL`) in the runtime owner table, and its region memory is securely zeroed on scope exit

#### Scenario: Package tests verified across all declared memory backends before publish
- **WHEN** a package declares `supported = ["tree", "slab"]` and `zero_storage_safe = true`
- **THEN** `prpl test` and `prpl publish` run the suite under `tree`, `slab`, and zero-storage modes and reject publication if outputs diverge across any supported approach

### Requirement: First-class PRPL testing, fuzzing, compute probes, and E2E-generated documentation
The toolchain SHALL support `test` blocks with table cases (`test "name {c.x}" for c in cases`), `{ ...any(), ... }` factories (100-run seeded property tests), `testing.snapshot` (`--update`, `--ci`), `testing.mock`/`tempdir`/`run`, enforced `@unit`/`@integration`/`@e2e` tiers (`E043`, `F007`), `prpl test --coverage` (`E040`), `prpl test --fuzz` type-driven fuzzing (`R-TST-8`), `std/probe` deterministic step/byte budget assertions (`R-TST-7`), `prpl mutate` with mandatory exclusion reasons (`E041`, `E044`, `S-TST-13..14`), and deterministic `prpl doc` / `prpl doc --check` generating ordered Markdown books, `kb.json`, man pages (`S-KB-1..8`, `R-TOOL-10`), and project `README.md` directly from passing E2E tests.

#### Scenario: Failing test prevents documentation and README generation
- **WHEN** any test in a package or repository E2E suite fails during `prpl doc`
- **THEN** `prpl doc` exits with code 1 and writes zero documentation or `README.md` files

#### Scenario: End-to-end tests generate the PRPL language book and repository README deterministically
- **WHEN** the repository E2E doc suite passes across both the VM oracle and compiled native binary
- **THEN** the generator deterministically writes `README.md`, `docs/language/` (pages, `index.md`, `book.md`, `kb.json`), `docs/internals/`, and CLI man pages containing real executed commands, recipes, helpers, outputs, and SHA-256 fingerprints with zero timestamps (`S-KB-8`)

#### Scenario: End-to-end tests contribute to coverage and mutation killing
- **WHEN** `prpl test --coverage` or `prpl mutate` executes a package containing `@e2e` tests invoking `testing.run`
- **THEN** the child process runs the active mutant and reports executed statement coverage back to the parent runner (`S-TST-14`)

### Requirement: Complete IDE, grammar, AI-model, playground, and data-ecosystem tooling
The ecosystem SHALL provide:
- A complete LSP server (`prpl lsp`) supporting diagnostics, completion, hover (`kb.json` backed), go-to-definition, document outline, quick fixes, cross-file rename, and canonical formatting (`R-TOOL-8`).
- Single-source TextMate and tree-sitter grammars generated from `prpl.gbnf` (`R-TOOL-9`).
- AI-model context artifacts: `llms.txt` (<4,000 tokens), `kb.json`, `prpl.gbnf`, and `prpl sig` (<2,000 tokens per package) (`R-TOOL-11`).
- A client-side WebAssembly browser demo/playground matching the prototype Web IDE UI (`R-TOOL-12`), embedding the compiled `prpl` frontend, Tier-0 VM, in-browser LSP worker, books, and a **live PIR→WASM compiler** executing PRPL via `WebAssembly.compile` on the browser's native JIT (with optional attach to the hardened Docker backend for native CPU/GPU/cluster runs), packaged together with the E2E-autogenerated language & internals documentation as a **GitHub Pages static site** (verifiable both locally via `./scripts/dev_pages.sh` and live on GitHub Pages).
- Cutover of the hardened Docker Compose Web IDE (`ide/vm-api`, `ide/web`, uid 10001, read-only rootfs, internal-only network) from the Python prototype VM onto the native compiled `prpl` binary and `prpl lsp`, passing all 22+ Playwright browser E2E steps and launchable locally via `./scripts/dev_ide.sh`.
- Python interop and Arrow/Parquet schema validation for `as` (`R-TOOL-13`).

#### Scenario: Browser Web Demo compiles and JIT-executes PRPL client-side without a server
- **WHEN** a user opens the GitHub Pages WASM Web Demo (or local `./scripts/dev_pages.sh` preview) and runs a PRPL book recipe in compiled WASM mode
- **THEN** the in-browser compiler lowers PIR to `.wasm`, executes it via `WebAssembly.compile` on the browser's native JIT with zero backend server calls, and matches the Tier-0 VM output byte for byte

#### Scenario: Docker Web IDE runs compiled prpl binary inside hardened sandbox
- **WHEN** the Docker Compose Web IDE stack runs its browser and sandbox E2E suite
- **THEN** the VM container runs as non-root uid 10001 with read-only rootfs and zero internet access, executes the native `prpl` binary and `prpl lsp`, and passes all 22+ browser steps

#### Scenario: Single-source grammars parse all documentation code blocks
- **WHEN** CI runs the grammar verification check
- **THEN** `prpl.gbnf`, the TextMate grammar, and the tree-sitter grammar all parse 100% of PRPL code blocks in `SPEC.md`, `PRPL-Syntax.md`, `llms.txt`, and both books without error

#### Scenario: Package signature fits small-model context budget
- **WHEN** `prpl sig` runs on any standard or workspace package
- **THEN** it emits the exported types, signatures, and doc summaries in canonical form under 2,000 tokens


### Requirement: Single-source stdlib/LSP/docs vocabulary, pruned synonyms, and real CLI/packaging workflows
The toolchain SHALL eliminate all drift between compiler, VM, C11 runtime, LSP, CLI, and documentation:
- **Single-source catalog & pruned idioms:** `crates/prpl-stdlib` SHALL be the single source of truth for built-ins, `std/*` modules, methods, and decorators across `prpl-check`, `prpl-vm`, `prpl-backend-c11`, `prpl-lsp`, and `docs/`. Canonical names SHALL be enforced everywhere (`queue.ring`, `board.open`/`board.put`, `stats.stddev`, `text(x)`, `is_err(r)`), redundant synonyms (`xs.any`, `includes`, `flat`, `fold`, duplicate method twins of properties like `xs.len()`/`n.abs()`/`f.floor()`) SHALL be pruned, and `prpl-lsp` SHALL embed `kb.json` at compile time so hover works from any directory.
- **Working CLI, formatting & supply-chain commands:** `prpl fmt <file>` SHALL format in-place by default (with `--check` for CI) and fix `..`/`..=`/`:`/`Page <T>` spacing; `prpl lock` SHALL resolve `pkg.toml` + hash cached trees + verify `--frozen` honestly; `prpl version` SHALL diff against the real git tag/baseline surface; `prpl publish` SHALL check real `git status --porcelain`, pass each supported memory backend to tests, and produce real cryptographic signatures; `prpl sec` SHALL report all escape hatches, freezes, license exceptions, and accurate `E035`/`E036` findings; `prpl fetch` SHALL pass `--` to `git` and reject path traversal; `prpl learn` snippets SHALL be parse-tested in CI; `prpl completions` and `man/prpl.1` SHALL cover all 22 subcommands.
- **Examples-per-capability & production release packaging:** A top-level `examples/` directory SHALL provide CI-verified, standalone runnable examples for every PRPL capability (including memory backends, OTel, `@stage`, `@gpu`, WASM, embedded, container, PyO3/Arrow, and streaming JSON). `scripts/package_release.sh` SHALL build stripped `--release` binaries stamped with unified version `1.0.0` (`env!("CARGO_PKG_VERSION")`), verify true two-build reproducibility across two clean build directories, emit real multi-component CycloneDX SBOMs, and validate `scripts/install.sh` (URL + local + portable SHA-256), `packaging/Dockerfile.toolchain` (with `cmake`/`g++` in builder and `zig`/`cc` in runtime), and Homebrew/APT/WinGet manifests.

#### Scenario: Clean-host native build works out of the box with release package and examples
- **WHEN** an external user installs the stripped `--release` `1.0.0` `prpl` archive (or builds `packaging/Dockerfile.toolchain`) and runs `prpl run` on every directory in `examples/`
- **THEN** `prpl --version` reports `1.0.0`, every capability example executes natively without errors, and `prpl fmt` formats files in-place cleanly

### Requirement: Self-contained beginner-proof Docs Portal, GitHub Pages publishing, and interactive 1 GB benchmark/OTel explorer
The static GitHub Pages portal (`site/`) and Browser IDE (`web/`) SHALL enable a first-time learner to self-explore PRPL end-to-end without external help:
- **Self-contained verified snippets & complete tutorial Books:** `docgen.rs` SHALL include referenced `fn`/`type` declarations so every code block in `README.md`, `docs/language/`, and `docs/internals/` runs standalone. The Language Book SHALL teach every fundamental construct (`fn`, `if`/`else`, `for`, `type`, `enum`/`is`, `or`, `cap`, `yield`/`|>`, units, `mem.limit`, `Ring`/`Board`, `prove`, packages) plus plain-English Home/Glossary, full 22-command CLI reference, OTel guide, memory-backend guide, distributed `@stage`/`prpl resume` guide, packaging/install guide, and benchmark guide — passing all 3 tasks of `docs/studies/USABILITY_STUDY_PROTOCOL.md`.
- **Interactive 1 GB ≤ 14 MB Benchmark & OTel Trace Explorer (`site/benchmarks.html`):** Built directly into the GitHub Pages portal and driven solely by real captured `benchmark_report.json` (zero mocked numbers), displaying interactive SVG/Canvas comparisons (`jq` DOM / `jq` NDJSON / `jq --stream` vs PRPL Local 14 MB vs PRPL 2-Container 14 MB/node), scrubbable RSS watermark timeline, animated 2-container execution flow, and a clickable Jaeger-style OTel Span Waterfall.
- **Hardened & intuitive Browser IDE + GitHub Pages publishing:** Fix "Try in Editor" (invoke `test` on `test "..."` blocks and pass `#code=`/`#example=` links from `site/`), add `00_hello.prpl` starter, `jq_streaming` preset, OTel Spans tab, `Prove` button, simplified toolbar, client-side search, fixed `book.html` TOC (`h1` chapters, clean backticks, pager), canonical `docs/` bundle (no stale Draft-6 `prototype/` docs), DOM XSS/CSRF/CSP hardening across `web/`/`ide/`/`site/`, `site/.nojekyll`, and a verified local-first `scripts/publish_pages.sh` workflow.

#### Scenario: First-time learner clicks Try in Editor and explores live 1 GB benchmark traces
- **WHEN** Playwright opens `site/index.html`, navigates to `site/language/book.html` and `site/benchmarks.html`, clicks `Try in Browser IDE` on any Book recipe, and runs the `jq_streaming` preset
- **THEN** the code loads directly in the IDE and prints real output (never `(no output)`), `site/benchmarks.html` renders real captured 1 GB RSS/throughput charts and clickable unified-`trace_id` OTel spans, and zero CSP/XSS/link errors occur

---

### Requirement: Local module aliases
A use declaration SHALL accept a local alias after a backtick path for standard, workspace and installed modules.

#### Scenario: Disambiguate exports
- **WHEN** two packages export the same function and record name
- **THEN** distinct aliases resolve each public value, type and function locally
- **AND** unaliased imports keep their existing bindings and package initialization occurs once per identity

#### Scenario: Preserve permissions
- **WHEN** a caller imports a network module under another name
- **THEN** the original capability checks and locked dependency identity still apply
- **AND** granting the required permission allows a valid call without changing the import

#### Scenario: Correct an alias
- **WHEN** two local bindings collide or a caller names a private export
- **THEN** CLI, editor and browser identify the offending use and show a correction
- **AND** renaming resolves references, hover, completion and definition navigation without editing other files

### Requirement: Enumerable registered identifiers
The standard library SHALL supply enumerable country and currency codes with typed metadata and strict lookup.
All consumers SHALL use the same versioned registry snapshot.

#### Scenario: List and select a country
- **WHEN** a program lists countries and selects BG using an enum and a normalized string
- **THEN** both return the same country, its display name, alpha-2, alpha-3 and numeric code
- **AND** iteration visits every registered entry exactly once in stable order

#### Scenario: Use currency metadata
- **WHEN** a program selects EUR from the currency list
- **THEN** the record supplies its code, name, numeric code and minor units
- **AND** the API identifies missing precision and supports multiple associations without inventing a unique currency

#### Scenario: Separate shape from membership
- **WHEN** the input has valid spelling but no assigned record in the selected dataset
- **THEN** the legacy normalizer retains its behavior and strict lookup reports the unknown value
- **AND** a later valid lookup succeeds offline and enumeration agrees with the editor

### Requirement: Structured validation results
Each standard validation domain SHALL provide a typed way to inspect its data and failure details.
Only finite domains SHALL offer exhaustive enumeration.

#### Scenario: Inspect parsed data
- **WHEN** a reader validates a phone number, IBAN, email, UUID, URL, IP address or semantic version
- **THEN** the documented result exposes relevant normalized components and typed errors
- **AND** each domain includes complete, malformed, boundary and recovery examples

#### Scenario: Verify every advertised member
- **WHEN** a generator encounters an unavailable validator or an unverified claim about compliance
- **THEN** generation fails with the offending member and target
- **AND** verified implementations and corrected scope descriptions restore generation

### Requirement: Civil and elapsed time
The time library SHALL distinguish instants, local dates and times, zoned values and durations.
It SHALL support explicit parse and format patterns, calendar operations and precise conversions.

#### Scenario: Reformat and reverse
- **WHEN** an instant at noon plus five minutes UTC on 15 January 2026 is rendered in Europe/Sofia
- **THEN** the selected pattern yields `15/01/2026 14:05 +02:00` and parsing recovers the original instant

#### Scenario: Cross a clock transition
- **WHEN** a program adds one calendar day and separately adds 24 elapsed hours across a daylight-saving transition
- **THEN** the calendar result preserves the requested local time where valid and the elapsed result preserves duration
- **AND** gaps and repeated times need documented disambiguation

#### Scenario: Handle invalid input
- **WHEN** a date, pattern, offset, zone, precision or duration lies outside its supported domain
- **THEN** conversion reports the failing part without silently rolling over or truncating
- **AND** a leap-day round trip succeeds after correction and legacy millisecond functions still work

### Requirement: Host time and configured NTP
The default wall clock SHALL use host time without network traffic.
A configured clock SHALL read the host first and query only the configured NTP endpoint with network permission.

#### Scenario: Run offline
- **WHEN** a project has no NTP setting
- **THEN** a wall-clock read uses host time without DNS or socket activity
- **AND** imports, formatting, monotonic reads and compilation send no network-time requests

#### Scenario: Use a configured server
- **WHEN** a deterministic loopback server returns a valid sample at a known offset
- **THEN** the caller observes the host sample, selected time, source, offset, delay and quality
- **AND** the operating system clock and monotonic timer remain unchanged by the API

#### Scenario: Handle unavailable time
- **WHEN** the query lacks permission, expires, receives an invalid reply or runs on an unsupported target
- **THEN** the result distinguishes failure from synchronization and exposes host availability
- **AND** denied calls never contact the endpoint and bounded retries release sockets
- **AND** a later valid sample succeeds without a process restart

### Requirement: Explain import cycles and unresolved packages
The loader SHALL reject unresolved and undeclared packages and every production import cycle. E013 SHALL report a shortest cycle, each original import site, its uses and ranked, applicable repairs. Editor diagnostics and JSON SHALL retain the complete path. Tests SHALL compile separately from production exports.

#### Scenario: Import through a test
- **WHEN** only a test of A imports B and B imports the production A
- **THEN** the test can run and importing A does not expose its tests
- **AND** moving the test import into production A fails with E013

#### Scenario: Find the smallest safe change
- **WHEN** several packages form a cycle with a proven unused import
- **THEN** the diagnostic offers removing it before larger changes
- **AND** a suggested move must not reintroduce a dependency path back to the cycle

### Requirement: Effective package permissions
Every package consumer SHALL validate manifests before execution, enforce declared export boundaries and restrict a dependency to the intersection of its own authority and applicable importer grants.

#### Scenario: Check a shared dependency
- **WHEN** two import paths apply different restrictions to a dependency
- **THEN** changing discovery order cannot grant a forbidden operation
- **AND** pipeline and direct call forms are subject to the same decision

#### Scenario: Recover from invalid input
- **WHEN** a manifest is invalid or a caller references a private declaration
- **THEN** the diagnostic identifies the responsible source using E050 or E002 respectively
- **AND** correcting the relevant manifest or interface restores ordinary execution

### Requirement: Effective workspace and package settings
PRPL SHALL validate all supported settings consistently, diagnose unsupported settings, honor declared entries and use one workspace lock and the stricter applicable policy.

#### Scenario: Build from a workspace member
- **WHEN** the workspace uses member patterns, inherited dependencies and stricter limits
- **THEN** root and member commands resolve the same sources and settings, verify hashes of all workspace members and external dependencies, and return E033 after a source edit until the root lock is refreshed or the original source restored
- **AND** a relocated executable preserves its configured memory budget

#### Scenario: Determine release compatibility offline
- **WHEN** the public interface changes relative to the last local registry release
- **THEN** version recommendations and publication compatibility checks agree on the impact
