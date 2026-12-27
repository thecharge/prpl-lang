# Packages, Private Repos & Secrets Hygiene

Which file keeps a build on the same package versions?
Try the [payments workspace](incremental-native-builds.md). The manifest lists dependencies. The lockfile records their resolved versions.

```mermaid
flowchart TD
  Manifest["pkg.toml"] --> Resolve["prpl lock --offline ."]
  Resolve --> Lock["prpl.lock"]
  Lock --> Build["prpl build --frozen --offline app/main.prpl"]
  Build --> Run["Run the program"]
  Run --> Result["net=124737"]
```

## Package Manifest (`pkg.toml`)

Define package metadata, compliance rules, and dependencies in `pkg.toml`.

```toml
[package]
name = "payments_api"
version = "1.0.0"
level = 2
license = "MIT"

[dependencies]
core_money = { path = "../core_money" }
risk_rules = { git = "https://git.corp.internal/fin/risk-rules.git", tag = "v1.4.0" }
corp_sdk = { version = "2.1.0", registry = "corp" }

[registries]
corp = "https://pkg.corp.internal/v1"

[auth.corp]
token_env = "CORP_PKG_TOKEN"
tls_ca_env = "CORP_CA_BUNDLE"

[auth.git]
ssh_key_env = "CORP_SSH_KEY_PATH"

[mirrors]
"https://git.corp.internal/prpl" = "https://mirror.corp.internal/prpl"

[licenses]
allow = ["MIT", "Apache-2.0", "BSD-3-Clause"]
```

Private Git repositories, self-hosted HTTPS registries, and local workspaces work today.
A public package registry is still in progress.

## Safe Private Repository Auth & Zero-Secrets Rule

Keep tokens, passwords, and private keys outside source files and manifests.

- Put only environment variable names (`token_env`, `ssh_key_env`, `tls_cert_env`) inside `[auth.<name>]`.
- PRPL rejects embedded URL credentials (`https://user:pass@host`) with compile error `E035`.
- PRPL rejects hardcoded API keys and private key blocks with `E035`.
- Git auth uses private `0700` `GIT_ASKPASS` temp directories and removes them automatically.
- HTTPS registry calls pass Bearer headers to `curl --config -` over stdin.
- Check lockfiles and logs for sensitive information before sharing them.

## Workspaces, Lockfiles & Offline Builds

Organize multi-package systems with `[workspace]` in the root `pkg.toml`.

```toml
[workspace]
members = ["core_money", "risk_engine", "ledger_store", "payments_api"]
```

See [incremental native builds](incremental-native-builds.md) for a working multi-package example.

Run `prpl lock` once when you upgrade an older workspace.
Each workspace member now records a `source_sha256` for its manifest and local PRPL files, including tests.
A private edit can leave the public API unchanged.
Missing local dependencies also trigger E033 during checking and building.
Restore the directory at the locked path, then verify its contents before changing the lock.
If you see E033, review the edit and restore the file or refresh the lock.
Use these commands from the workspace root.

| Command | Action |
| --- | --- |
| `prpl lock` | Resolves exact versions with Minimal Version Selection (MVS) |
| `prpl lock --frozen` | Fails if `prpl.lock` does not match `pkg.toml` |
| `prpl build --frozen --offline` | Compiles strictly from the local cache with zero network |
| `prpl publish` | Creates `artifact.tar.gz` and a transitive CycloneDX SBOM |

## Publishing a local package

Run `prpl publish --registry ../registry` from the package root.
Use a new version for each publication. Existing versions cannot change.

PRPL selects root-level PRPL sources, tests, `pkg.toml`, `prpl.lock`, `LICENSE` and `README.md` by default.
It adds the declared license file and readme.
Use exact filenames under `[package]` to replace the default list.

```toml
[package]
include = ["lib.prpl", "lib_test.prpl", "rates.csv"]
exclude = ["notes.txt"]
```

Exclusions take priority. PRPL always includes `pkg.toml`.
Selected files must contain UTF-8 text. PRPL rejects hidden files, symbolic links and nested paths.
Review all selected files for sensitive content before publishing.

Use `--require-signature` with `PRPL_SIGNING_KEY` for local HMAC authentication.
Keep this shared secret outside the project. Without a key, the default mode records only a digest.
The v2 payload binds the archive, source tree, API surface and software bill of materials.

## Security & Supply-Chain Audits (`prpl audit`)

Run `prpl audit` to inspect lockfile hashes, licenses, vulnerabilities, and secrets.

```bash
prpl audit --strict
prpl audit --licenses --json
prpl audit --sbom > sbom.cdx.json
```

See the complete 4-package production workspace in `examples/21_payments_workspace/`.

## Audited Dependency Freezes (`[[freeze]]`)

Pin a dependency to an exact version with an audited reason and tracking issue.

```toml
[[freeze]]
package = "core_money"
version = "1.0.0"
reason = "PCI compliance audit window"
issue = "SEC-412"
```
