## ADDED Requirements

### Requirement: Beta `std/http` TLS and `std/db` live SQL drivers in standard library (`Gap 09`)
`crates/prpl-stdlib` SHALL expose complete typed signatures, capability requirements (`net = true`, `db = true`), and **`E016`** taint metadata for `http.post`, `http.put`, `http.delete`, `http.request`, `http.serve_tls`, `db.open`, `db.close`, `db.exec`, `db.begin`, `db.commit`, and `db.rollback` across VM and native C11, while rejecting unsupported IO statically on `no_std` embedded profiles.

#### Scenario: Missing `db` capability rejected statically on `db.open` (`B16a`)
- **WHEN** a Level 2 or Level 3 package calls `db.open("sqlite://:memory:")` without `[capabilities] db = true` in `pkg.toml`
- **THEN** `prpl check` SHALL reject the build with `E015`.

### Requirement: Static `sndv.xyz` registry resolution in `prpl-pkg` (`Gap 15`)
`prpl-pkg` SHALL support resolving package names and SemVer ranges against static JSON/NDJSON indexes hosted at `https://prpl.sndv.xyz/registry/` with SHA-256 verification, offline cache reuse, and lockfile pinning.

#### Scenario: Offline cache satisfies previously locked `sndv.xyz` registry dependency (`B12h`)
- **WHEN** `prpl build --offline` runs after `prpl lock` fetched a package from `https://prpl.sndv.xyz/registry/`
- **THEN** `prpl-pkg` resolves the package from `.prpl-cache/` with zero network calls and verifies its exact SHA-256 digest.

### Requirement: Workspace-root `prpl.lock` discovery for frozen offline builds (`Gap 05`)
`prpl build --frozen --offline` and `prpl run --frozen --offline` SHALL walk ancestor directories to resolve the enclosing workspace root `prpl.lock` identically whether invoked from the workspace root, a member package directory, or an unrelated working directory.

#### Scenario: Payments workspace member builds frozen offline from any CWD (`B12b`)
- **WHEN** `prpl lock --offline` succeeds at `examples/21_payments_workspace/` and `prpl build --frozen --offline app/main.prpl` runs from the workspace root, from `app/`, and from `/tmp`
- **THEN** all three invocations resolve the single workspace `prpl.lock`, execute with zero network requests, produce exact net `124737`, and reject a modified transitive dependency with `E033` without mutating `prpl.lock`.

### Requirement: Clean, publishable, test-covering `prpl init` starter scaffold (`Gap 06`)
`prpl init <name>` SHALL generate a ready-to-publish project whose `pkg.toml` includes `[[package.authors]]`, whose `main_test.prpl` imports and tests the production function exported from `main.prpl` (zero duplicate `E054` symbols), and whose default test run covers `> 0` production statements and fails if the production greeting is mutated.

#### Scenario: Fresh `prpl init` project passes `check`, `test --coverage`, `mutate`, and `publish` (`B10c`, `B12g`)
- **WHEN** a user runs `prpl init hello` outside the repository checkout
- **THEN** `prpl test --coverage` reports non-zero production statement coverage, mutating `greet` in `main.prpl` fails `main_test.prpl`, and `prpl publish` encounters zero `E050` author or `E054` duplicate-symbol errors.

### Requirement: Atomic, immutable, clean-tree `prpl publish` (`Gap 33`)
`prpl publish` SHALL stage archives in a temporary directory, apply strict manifest include/exclude filtering (never bundling stray local compiled binaries such as `./hello` or `.gitignore`), enforce signing verification **before** moving the archive into the registry directory, and reject republishing modified content under an already-published version.

#### Scenario: Failed signing and duplicate-version overwrite leave registry untouched (`B12g`, `B12h`)
- **WHEN** `prpl publish --require-signature` fails due to missing `PRPL_SIGNING_KEY`, or a second `prpl publish` attempts to publish modified code under the existing `0.1.0` version
- **THEN** failed signing leaves zero `artifact.tar.gz` files behind, duplicate-version publish exits non-zero preserving the original `0.1.0` archive bytes unchanged, and valid archives contain zero local binaries or `.gitignore` files.

### Requirement: Collision-safe `prpl spell --fix`, shared CLI/LSP `[spell]` config, and calibrated dictionary (`Gap 34`, `Gap 35`)
`prpl spell --fix` SHALL verify lexical and cross-module binding identity before renaming any identifier, refusing atomically (zero file writes, non-zero exit) if the replacement collides with or shadows an existing binding. `prpl-spell` and `prpl-lsp` SHALL load the exact same `[spell]` configuration (`dictionary_file`, `extra_words`, `ignore`, `forbidden_words`, `exclude_paths`, and inline suppressions). `prpl spell --check <missing>` SHALL exit non-zero on missing paths, and the built-in technical dictionary SHALL be calibrated so shipped `examples/` and `docs/` pass `prpl spell --check`.

#### Scenario: Colliding `spell --fix` rejected atomically and LSP matches CLI `[spell]` (`B11d`, `B11e`, `B13a`)
- **WHEN** `prpl spell --fix` runs on `let input = 1; let inpt = 2; print(input + inpt)` and LSP opens a project with `dictionary_file`, `extra_words`, `ignore`, and `forbidden_words`
- **THEN** `spell --fix` refuses the colliding rename preserving output `3` and file hashes, `prpl spell --check missing` exits non-zero, LSP diagnostics match `prpl spell --json` identically (including dynamic dictionary edits), and shipped `examples/` and `docs/` pass `prpl spell --check` with zero false-positive noise.

### Requirement: Accurate native fault source lines, diagnostics, and CLI surface alignment (`Gap 12`)
Native C11 runtime faults (`F002`, `F003`, `F005`, `F006`) SHALL report the exact `.prpl` source line number (never `line 0`). Missing source files SHALL emit a dedicated file-not-found diagnostic (never `E001` syntax error). `E030` hints SHALL adapt to standalone scripts (never suggesting `pkg.toml` when no package exists). Every dispatched CLI command (`config`, `diag`, and all 28 advertised commands) SHALL match `--help`, `man/prpl.1`, shell completions, and guides (`targets-and-os.md` including `--level 3` for GPU commands, and consistent level/DAP documentation).

#### Scenario: Native fault line numbers, missing file diagnostic, and CLI surface parity (`B11a`, `B13b`, `B14a`)
- **WHEN** a native binary triggers `F002`/`F003`/`F005`, a user runs `prpl check nonexistent.prpl`, and CLI inventory compares `main.rs` dispatch against `--help`, `man/prpl.1`, and completions
- **THEN** native faults print the exact `.prpl` line matching VM, missing files report a file-not-found error distinct from `E001`, and zero undocumented or stale CLI commands exist.
