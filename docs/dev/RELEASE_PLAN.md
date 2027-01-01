# PRPL Release Plan and `$0`-Budget Ecosystem Ledger

This plan defines the single release sequence for PRPL and tracks every `$0`-budget external PR.
It removes all contradictions across `AGENTS.md`, `docs/dev/WORKFLOW.md`, and `.agents/skills/prpl-release-actions/SKILL.md`.

## 1. Sane, Contradiction-Free Release Sequence

Every release follows seven strict stages in order.
GitHub Actions stays disabled at rest (`enabled: false`) until the owner authorizes a release window.

### Stage 1: Pre-Tag Local Shift-Left Gates

Run all local checks while GitHub Actions remains disabled.

1. Verify version and manifest sync with `python3 -B scripts/sync_version.py --check`.
2. Verify package manifests with `python3 -B scripts/render_package_manifests.py --check`.
3. Run inventory, docs, site, and hypergraph gates (`scripts/test_inventory.py`, `scripts/verify_docs_excellence.py`, `scripts/build_pages.py --check-drift --check-links`).
4. Verify strict graph compliance with `prpl graph gates --strict` and `prpl graph policy check --json`.
5. Run cold `target/bin/prpl-task verify-all` within 10 minutes and run `scripts/reproducible_builds.sh`.

### Stage 2: Immutable Sealed Candidate and Tag

Seal the exact candidate commit before any remote action.

1. Generate `prepush-seal.json` with authenticated gate receipts and verify it with `scripts/release_pipeline.py --verify-seal`.
2. Create an annotated local tag (`v1.0.0-alpha.8.9`) on the exact sealed commit.
3. Keep `SLSA gitCommit` equal to the tag commit forever.
4. Never move or force-push a binary release tag (`git tag -f` is forbidden).

### Stage 3: Explicit User Authorization Gate

Stop after sealing the local candidate and tag.

1. Request explicit user authorization for that specific release before enabling GitHub Actions.
2. Request explicit user authorization before pushing `main` or pushing the release tag.
3. Never treat a general release task as permission to enable Actions or create linked worktrees.

### Stage 4: Remote Actions Window (`workflow_dispatch`)

Open the remote window only after explicit owner approval.

1. Enable GitHub Actions with `allowed_actions=selected`, `github_owned_allowed=true`, and `thecharge/*` only.
2. Push `main` and the immutable tag atomically (`git push --atomic origin main v1.0.0-alpha.8.9`).
3. Dispatch `cross-release.yml` for all five targets (`linux-x86_64`, `linux-aarch64`, `macos-aarch64`, `macos-x86_64`, `windows-x86_64`).
4. Dispatch `gpu-ci.yml` to verify Linux Lavapipe/WebGPU, Windows WARP DX12, and macOS 15 MSL compile-only shaders.
5. Dispatch `client-verify.yml` to verify Linux X11, macOS AppKit, iOS Simulator, Android KVM AVD, and Windows WARP.
6. Confirm all five `*.evidence.json`, CycloneDX 1.6 SBOM/CBOM, `prpl-release-v3` dual signatures, and SLSA attestations pass.
7. Run `scripts/verify_release_assets.py` against all five published release archives.

### Stage 5: Disable Actions Immediately After Green

Close the remote window as soon as every release and Pages run finishes green.

1. Disable Actions via `gh api -X PUT repos/thecharge/prpl-lang/actions/permissions -F enabled=false`.
2. Confirm `gh api repos/thecharge/prpl-lang/actions/permissions --jq '.enabled'` prints `false`.
3. Verify `https://prpl.sndv.xyz/` serves the new release version.
4. Cancel queued runs and disable Actions right away if any workflow stalls or aborts.

### Stage 6: Post-Tag Manifest SHA-256 Commit

Update package manifests on `main` after the binary tag is live.

1. Render live checksums with `python3 -B scripts/render_package_manifests.py --checksums SHA256SUMS.txt`.
2. Commit updated manifests on `main` (`Formula/prpl.rb`, `bucket/prpl.json`, `packaging/winget/`, `packaging/windows/`, `packaging/snap/`, `packaging/aur/`).
3. Verify `git rev-parse v1.0.0-alpha.8.9` still matches the original sealed binary commit.
4. Verify `python3 -B scripts/render_package_manifests.py --check` exits 0.
5. Submit the post-tag external ecosystem PRs listed in Section 2.

### Stage 7: Clean-Room Post-Release Audit

Audit the published binaries from a clean environment.

1. Run clean-room adversarial verification and `lang-bench-360` against the published `v1.0.0-alpha.8.9` release archives.
2. Confirm zero regressions against the sealed candidate evidence.
3. Archive the completed OpenSpec change (`openspec archive deliver-prpl-alpha-8-9`).

## 2. Exact `$0`-Budget Ecosystem PRs and Distribution Ledger

Every channel below costs `$0` on public repositories and free open-source registries.
The table separates local repo readiness from post-tag SHA-256 updates and pending external PRs.

| Channel | Exact Local Files in Repo | Current Status | Target Upstream Repo / Registry | Exact Post-Tag Action |
|---|---|---|---|---|
| **Homebrew Tap** | `Formula/prpl.rb`, `packaging/distribution.toml`, `scripts/render_package_manifests.py` | Blocked on `v1.0.0-alpha.8.9` tag SHA-256 | `thecharge/prpl-lang` root tap (`Homebrew/homebrew-core` gated on `1.0.0` + stars) | Render live SHA-256s on `main`, push, and test `brew install thecharge/prpl-lang/prpl`. |
| **Scoop Bucket** | `bucket/prpl.json`, `packaging/distribution.toml`, `scripts/render_package_manifests.py` | Blocked on `v1.0.0-alpha.8.9` tag SHA-256 | `thecharge/prpl-lang` root bucket (`ScoopInstaller/Extras` gated on `1.0.0` + stars) | Render live Windows `.zip` SHA-256 on `main`, push, and test `scoop install`. |
| **WinGet** | `packaging/winget/thecharge.prpl.yaml`, `packaging/windows/install.ps1` | Blocked on `v1.0.0-alpha.8.9` tag SHA-256; External PR pending | `microsoft/winget-pkgs` (`thecharge.prpl`) | Render live Windows SHA-256, run `winget validate`, and open PR to `microsoft/winget-pkgs`. |
| **Snapcraft** | `packaging/snap/snapcraft.yaml` | Blocked on `v1.0.0-alpha.8.9` tag SHA-256; External PR pending | Snap Store (`snapcraft.io`, `prpl`) | Render Linux amd64/arm64 SHA-256s, request classic confinement review, and publish. |
| **Nix Flake / Nixpkgs** | `flake.nix`, `Cargo.lock` | Ready locally; External PR pending | `github:thecharge/prpl-lang` and `NixOS/nixpkgs` (`pkgs/by-name/pr/prpl/package.nix`) | Run `nix flake check` on tag and open `NixOS/nixpkgs` PR (`nixpkgs-review`). |
| **AUR (`prpl-bin`)** | `packaging/aur/PKGBUILD`, `packaging/aur/.SRCINFO` | Blocked on `v1.0.0-alpha.8.9` tag SHA-256; External PR pending | `aur.archlinux.org/prpl-bin.git` (`prpl-bin`) | Render Linux SHA-256s, validate with `namcap`, and push `PKGBUILD` + `.SRCINFO`. |
| **Cargo / crates.io (Optional)** | `Cargo.toml`, `crates/prpl-cli/Cargo.toml` | Ready locally (optional `$0` channel) | `crates.io` (`prpl-cli`) | Optional `cargo publish --dry-run` and publish after `1.0.0` API freeze. |
| **VS Code & Open VSX** | `editors/vscode-prpl/` (`package.json`, `extension.js`, `syntaxes/prpl.tmLanguage.json`, `icon.png`, `CHANGELOG.md`) | Ready locally; External PR pending | Visual Studio Marketplace (`radoslav-sandov.prpl-lang`) and Open VSX | Run `vsce publish` and `ovsx publish` after tag publication. |
| **JetBrains Marketplace** | None yet (`editors/textmate/prpl.tmLanguage.json` and `prpl lsp` exist; no `editors/jetbrains/`) | External PR pending (plugin scaffold not yet authored) | JetBrains Marketplace (`plugins.jetbrains.com`) | Author TextMate + LSP4IJ plugin wrapper and submit free OSS plugin. |
| **Neovim / Tree-sitter** | `editors/neovim/prpl.lua`, `editors/tree-sitter-prpl/` (`grammar.js`, `package.json`, `queries/*.scm`, `test/corpus/`) | Ready locally; External PR pending | `thecharge/tree-sitter-prpl`, `neovim/neovim`, `nvim-treesitter`, `nvim-lspconfig` | Tag `thecharge/tree-sitter-prpl`, then open Neovim filetype, parser, and LSP PRs. |
| **Zed Extension** | `editors/zed/` (`extension.toml`, `Cargo.toml`, `src/lib.rs`, `languages/prpl/`, `settings.json`) | Ready locally; External PR pending | `zed-industries/extensions` | Pin `tree-sitter-prpl` commit SHA in `extension.toml` and open `zed-industries/extensions` PR. |
| **GitHub Actions `$0` Runners** | `.github/workflows/cross-release.yml`, `gpu-ci.yml`, `client-verify.yml`, `scorecard.yml` | Ready locally (disabled at rest; owner approval required) | GitHub Actions free public-repo runners (Linux x64/arm64, macOS 15 x64/arm64, Windows x64, Lavapipe, WebGPU, Android/iOS) | Enable Actions after owner approval, run `workflow_dispatch` on all three release workflows, then disable. |

### Status Summary

- **12 total `$0`-budget channels tracked** in the core distribution ledger.
- **5 channels blocked on `v1.0.0-alpha.8.9` tag SHA-256:** Homebrew Tap, Scoop Bucket, WinGet, Snapcraft, and AUR.
- **6 channels ready locally (external actions pending):** Nix, Cargo (optional), VS Code/Open VSX, Neovim/Tree-sitter, Zed, and Actions.
- **1 channel requiring initial plugin scaffold:** JetBrains Marketplace (no `editors/jetbrains/` directory yet).
- **More visibility and registry PRs:** See [VISIBILITY_AND_ECOSYSTEM_TRACKER.md](VISIBILITY_AND_ECOSYSTEM_TRACKER.md) for `jdx/mise`, Helix, highlighters, SchemaStore, benchmarks, and discovery PRs.
