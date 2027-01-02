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

### 1.1 Twenty-Minute End-to-End Release Budget

The full release target includes every stage below.
`scripts/release_pipeline.py` uses one monotonic clock and reserves 60 seconds for cleanup.
It charges repeated waves against the same stage and reports elapsed seconds on standard error.
It stops overdue commands and checks the remaining budget before publication and live checks.
Remote verification, post-tag audit and final cleanup still need separate timing evidence.
The driver alone cannot certify the full target.

The planner checks authenticated task receipts against SQLite before selecting work.
The runner uses `prpl graph receipt` to compute and verify the same digest as the planner.
It checks cached commands and environment variables again before skipping tasks.
An old receipt with a different digest triggers a fresh run.
Missing renewable evidence can start producer tasks. Structural violations block them.
The driver runs dirty Rust and web mutations before either package build.
It checks the workspace inventory and runs the locked `MUT-001` query even on cache hits.
Use `python3 -B scripts/check_mutation_evidence.py --db PATH` to inspect a separate indexed database.
Always check final strict gates and candidate-bound evidence.

The cryptographic inventory records hashes for the four staged tools.
It lists selected compiler dependencies and cryptographic assets from the task runner source.
The staged compiler separately builds an HTTPS fixture and reports its TLS capabilities.
This compile check makes no network request. Live TLS behavior needs separate tests.

| Elapsed Window | Seconds | Stage | Required Outcome |
|---|---:|---|---|
| 00:00–00:30 | 30 | `preflight` | Workspace checks, disk reserve, graph index, and release plan. |
| 00:30–05:30 | 300 | `mutations_and_tests` | Rust, C11, and web mutation gates plus independent local tests. |
| 05:30–08:30 | 180 | `package_and_rehearsal` | Dual reproducible builds, distribution rehearsal, and candidate tests. |
| 08:30–09:30 | 60 | `perf_policy_seal` | Isolated performance gate, final strict policy verdict, and candidate seal. |
| 09:30–15:30 | 360 | `remote_verification` | Owner approval plus remote five-target, GPU, and client checks. |
| 15:30–16:15 | 45 | `publish` | Publish verified archives, packages, and static site. |
| 16:15–17:00 | 45 | `live_verify` | Verify downloads, clean installs, live site readback, and disabled Actions. |
| 17:00–18:30 | 90 | `post_tag_audit` | Update live SHA-256 manifests and run clean-room public audits. |
| 18:30–19:30 | 60 | `final_cleanup` | Stop owned workers, remove owned scratch, and verify final evidence. |
| 19:30–20:00 | 30 | `reserve` | Variation reserve only; finishes at 1,200 seconds or later miss target. |

Track three release milestones on every run:

- **Locally qualified (`09:30` / 570 s):** Local evidence, identical dual builds, and candidate seal complete.
- **Live and verified (`17:00` / 1,020 s):** All five archives, signatures, site, and clean installs pass.
- **Release complete (`< 20:00` / 1,200 s):** Manifest updates, public audit, and final cleanup succeed.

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

- **12 core packaging and IDE channels** are tracked in Section 2.
- **5 channels wait on `v1.0.0-alpha.8.9` tag SHA-256s:** Homebrew Tap, Scoop Bucket, WinGet, Snapcraft, and AUR.
- **6 channels are ready locally:** Nix, Cargo (optional), VS Code/Open VSX, Neovim/Tree-sitter, Zed, and Actions.
- **1 channel needs a plugin scaffold:** JetBrains Marketplace (`editors/jetbrains/` not yet authored).

## 3. Language, Syntax, Highlighter, Registry, and Discovery PRs

A programming language needs upstream registration for syntax highlighting, code counting, schemas, benchmarks, and discovery.
Every entry below costs `$0` and tracks local source artifacts, upstream targets, current status, and update rules.

### 3.1 Active Submitted Language Discovery PRs

| Upstream Repo | PR URL | Current Status | Version | Future Update Trigger |
|---|---|---|---|---|
| `aallan/agentlanguages` | https://github.com/aallan/agentlanguages/pull/167 | Open | `alpha.8.8` | Update history, maturity (`production_ready` at `1.0.0`), and GBNF benchmark numbers. |
| `breck7/pldb` | https://github.com/breck7/pldb/pull/740 | Open | `alpha.8.8` | Update `latestVersion`, docs links, and GPU/MCU `compilesTo` entries on release. |
| `leachim6/hello-world` | https://github.com/leachim6/hello-world/pull/1876 | Open | `alpha.8.8` | Re-submit with third-party citations if closed for notability. |
| `appcypher/awesome-wasm-langs` | https://github.com/appcypher/awesome-wasm-langs/pull/196 | Open | `alpha.8.8` | Promote status from Unstable to Stable at `1.0.0`. |
| `mbasso/awesome-wasm` | https://github.com/mbasso/awesome-wasm/pull/485 | Open | `alpha.8.8` | Refresh description and live browser IDE link on major milestones. |
| `nhivp/Awesome-Embedded` | https://github.com/nhivp/Awesome-Embedded/pull/168 | Open | `alpha.8.8` | Add newly supported MCU boards on each release. |

### 3.2 Syntax, Grammar, Highlighter, and Code-Counter PRs

| Target Repo | Category | Local Source of Truth | Current Status / Gate | Exact Submission Action |
|---|---|---|---|---|
| `thecharge/tree-sitter-prpl` | Tree-sitter AST | `editors/tree-sitter-prpl/`, `editors/gen_grammars.py` | Ready locally; tag pending | Publish MIT repo, run corpus CI, and tag semver release. |
| `helix-editor/helix` | Editor & queries | `editors/helix/languages.toml`, `editors/tree-sitter-prpl/queries/` | Ready after `tree-sitter-prpl` tag | Pass `cargo xtask query-check prpl` and submit PR. |
| `github-linguist/linguist` | GitHub syntax & stats | `editors/textmate/prpl.tmLanguage.json` | Gated on `>= 2,000` external `.prpl` files | Track GitHub search volume; submit PCRE-safe MIT grammar when threshold met. |
| `shikijs/textmate-grammars-themes` | Web docs highlighter | `editors/textmate/prpl.tmLanguage.json` | Blocked on GitHub Linguist merge | Submit `sources-grammars.ts` and sample immediately after Linguist merges. |
| `pygments/pygments` | Docs/LaTeX highlighter | `editors/gen_grammars.py` (lexer source) | Pending (`PrplLexer` PR in `8.9`) | Author `PrplLexer` + tests, pass `tox -e mapfiles`, open PR. |
| `highlightjs/highlight.js` | Web highlighter | `editors/gen_grammars.py` | Pending (`thecharge/highlightjs-prpl`) | Publish npm package, then open `SUPPORTED_LANGUAGES.md` PR. |
| `rouge-ruby/rouge` | GitLab/Jekyll highlighter | Hand-authored Ruby lexer | Pending (manual Ruby code required) | Author `lib/rouge/lexers/prpl.rb` manually and submit PR. |
| `PrismJS/prism` | Web highlighter | `components/prism-prpl.js` | Upstream frozen for Prism v2 | Monitor Prism v2 reopen and submit `prism-prpl.js` PR. |
| `alecthomas/chroma` | Hugo/Go highlighter | `editors/textmate/prpl.tmLanguage.json` | Pending (`8.9`/`1.0.0`) | Add XML lexer + golden test and open `alecthomas/chroma` PR. |
| `sharkdp/bat` (`syntect`) | Terminal highlighter | `editors/textmate/prpl.tmLanguage.json` | Pending (after Linguist / TextMate freeze) | Submit Sublime/TextMate syntax submodule PR to `sharkdp/bat`. |
| `XAMPPRocky/tokei` & `boyter/scc` | Code counters | `.prpl` extension & comment rules (`//`, `/* */`) | Pending (`8.9`) | Open PRs adding `.prpl` to `languages.json` in `tokei` and `scc`. |

### 3.3 Registries, Tooling, Benchmarks, and Discovery PRs

| Target Repo | Category | Local Source of Truth | Current Status / Gate | Exact Submission Action |
|---|---|---|---|---|
| `jdx/mise` | Version manager | Release tarballs (`cross-release.yml`) | Blocked on `8.9` release tag | Verify `mise use github:thecharge/prpl-lang` and PR `registry/prpl.toml`. |
| `SchemaStore/schemastore` | Manifest schema | `pkg.toml` & `cluster.toml` JSON Schema | Pending live schema URL on `prpl.sndv.xyz` | Publish draft-2020-12 JSON Schema, then open SchemaStore PR. |
| `freeCodeCamp/devdocs` | Docs aggregator | `site/` (`https://prpl.sndv.xyz/`) | Gated on `1.0.0` + upstream issue | Open request issue at `1.0.0`, then submit Ruby scraper PR. |
| `compiler-explorer/compiler-explorer` | Interactive disassembler | `prpl build --emit-llvm` / `--emit-c` | Gated on `1.0.0` + `--emit-asm` | Submit `compiler-explorer` + `infra` install YAML PRs at `1.0.0`. |
| `zupat/related_post_gen` | Public benchmark | PRPL implementation + Docker build | Pending (`8.9`) | Verify reference output hash and open PR. |
| `kostya/benchmarks` | Public benchmark | `json`, `brainfuck`, `matmul`, `base64`, `havlak` | Pending (`8.9`) | Verify outputs and build flags, then open PR. |
| `salsa.debian.org` (Benchmarks Game) | Public benchmark | Reproducible Debian native build | Gated on `1.0.0` | Submit after `1.0.0` release. |
| Rosetta Code (`Category:PRPL`) | Language corpus | 10+ `prpl test`-verified solutions | Pending (`8.9`) | Create `Category:PRPL` and publish 10+ verified tasks. |
| Zenodo (`13.6`) | Research paper | `docs/research/hypergraph-vectors/dist/` | Ready locally (`SHA256SUMS.txt` verified) | Upload `hypervec-zenodo.zip` via `publish_zenodo.py` on release. |

## 4. Future Change Triggers and Upstream Maintenance Matrix

Whenever PRPL changes, check this table to keep every upstream repository synchronized without drift.
Also update [VISIBILITY_AND_ECOSYSTEM_TRACKER.md](VISIBILITY_AND_ECOSYSTEM_TRACKER.md) whenever any PR opens, updates, merges, or closes.

| What Changed in `prpl-lang` | Local Command to Regenerate First | Upstream Repos That Must Be Updated | Cadence |
|---|---|---|---|
| **Keywords, operators, decorators, or string/number literals** (`crates/prpl-syntax/`) | `python3 -B editors/gen_grammars.py` + `prpl doc --check docs/books_doc_test.prpl` | `thecharge/tree-sitter-prpl`, `vscode-prpl` / Open VSX, `helix`, `zed`, `neovim`, `linguist`, `shiki`, `pygments`, `highlightjs`, `rouge`, `prism`, `chroma`, `bat` | Every syntax change |
| **Manifest schema fields** (`pkg.toml`, `cluster.toml`, `prpl.lock`) | Regenerate JSON Schema on `site/` and run `scripts/build_pages.py --check-drift` | `SchemaStore/schemastore`, `editors/vscode-prpl/`, `editors/zed/` | Every manifest change |
| **New release tag** (`alpha.8.9`, `alpha.8.10`, `1.0.0`) | `scripts/render_package_manifests.py --checksums SHA256SUMS.txt` | `Formula/prpl.rb`, `bucket/prpl.json`, `microsoft/winget-pkgs`, `aur/prpl-bin`, `snapcraft`, `NixOS/nixpkgs`, `jdx/mise`, `breck7/pldb`, `aallan/agentlanguages` | Every release |
| **Maturity milestone (`1.0.0` GA)** | Seal `1.0.0` tag and verify all 5 platform archives | `Homebrew/homebrew-core`, `ScoopInstaller/Extras`, `awesome-wasm-langs`, `awesome-wasm`, `devdocs`, `compiler-explorer`, `salsa.debian.org` | At `1.0.0` |
| **New MCU, GPU, or OS target** | Update `boards/`, `docs/guides/targets-and-os.md`, `tests/language/provider_matrix.tsv` | `nhivp/Awesome-Embedded`, `breck7/pldb`, `aallan/agentlanguages`, `compiler-explorer` | Per target addition |
| **New 360° benchmark, proof, or GBNF results** | Re-run `lang-bench-360`, `scripts/verify_formal.sh`, and `publish_zenodo.py --build --dry-run` | `aallan/agentlanguages`, `zupat/related_post_gen`, `kostya/benchmarks`, Zenodo paper | Per major benchmark update |
