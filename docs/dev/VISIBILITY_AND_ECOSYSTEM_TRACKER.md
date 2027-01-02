# PRPL Visibility and Ecosystem Tracker

This tracker records external PRPL submissions, repository metadata, and gated ecosystem targets.
Update this document on every minor release (`8.9`, `1.0.0`) and whenever an upstream PR merges or closes.

## Repository Metadata Baseline

- **GitHub description:** `PRPL — a typed systems language designed for human ↔ agent co-authorship.`
- **GitHub topics:** `ai-agents`, `compiler`, `embedded`, `formal-verification`, `gbnf`, `programming-language`, `systems-programming`, `wasm`, `z3`
- **Public docs verified (HTTP 200):** `https://prpl.sndv.xyz/prpl.gbnf`, `https://raw.githubusercontent.com/thecharge/prpl-lang/main/docs/DESIGN.md`

## Table 1: Submitted / Active PRs

| Repo | PR URL | Status | Version Submitted | Future Additions / Maintenance Needed (`8.9` / `1.0.0`) |
|---|---|---|---|---|
| `aallan/agentlanguages` | https://github.com/aallan/agentlanguages/pull/167 | Merged | `1.0.0-alpha.8.8` | Update `history`, `maturity` (`production_ready` at `1.0.0`), and constrained-decoding benchmark numbers. |
| `breck7/pldb` | https://github.com/breck7/pldb/pull/740 | Merged | `1.0.0-alpha.8.8` | Add `latestVersion`, `docs`, and `compilesTo` GPU/MCU notes after `1.0.0` release. |
| `leachim6/hello-world` | https://github.com/leachim6/hello-world/pull/1876 | Open | `1.0.0-alpha.8.8` | If closed for COI/notability, re-submit via third-party citation after external coverage grows. |
| `appcypher/awesome-wasm-langs` | https://github.com/appcypher/awesome-wasm-langs/pull/196 | Open | `1.0.0-alpha.8.8` | Move from `:hatching_chick:` (Unstable) to `:hatched_chick:` (Stable) at `1.0.0`. |
| `mbasso/awesome-wasm` | https://github.com/mbasso/awesome-wasm/pull/485 | Open | `1.0.0-alpha.8.8` | Keep description and IDE link current at `1.0.0`. |
| `nhivp/Awesome-Embedded` | https://github.com/nhivp/Awesome-Embedded/pull/168 | Open | `1.0.0-alpha.8.8` | Update supported MCU list as new targets ship in `8.9` and `1.0.0`. |
| `microsoft/winget-pkgs` | https://github.com/microsoft/winget-pkgs/pull/525886 | Open | `1.0.0-alpha.8.9` | Track WinGet CI validation and bump manifest on `1.0.0`. |
| `zupat/related_post_gen` | https://github.com/zupat/related_post_gen/pull/645 | Open | `1.0.0-alpha.8.9` | Verified `~50 ms` (w/o IO), `~19.5 MB` RSS, `scripts/verify.py` PASS; bump tarball on `1.0.0`. |
| `kostya/benchmarks` | https://github.com/kostya/benchmarks/pull/528 | Open | `1.0.0-alpha.8.9` | Verified `matmul` (`2.55 s`) and `base64` (`~2.6 s`); add `brainfuck`, `json`, `primes` in follow-up. |
| `pygments/pygments` | https://github.com/pygments/pygments/pull/3906 | Open | `1.0.0-alpha.8.9` | `PrplLexer` (`2,078` pytest checks passed, zero `Error` tokens); monitor upstream review. |
| `NixOS/nixpkgs` | https://github.com/NixOS/nixpkgs/pull/610520 | Open | `1.0.0-alpha.8.9` | `pkgs/by-name/pr/prpl/package.nix` with NAR SRI hash + `Cargo.lock`; monitor OfBorg review. |
| `neovim/neovim` | https://github.com/neovim/neovim/pull/43709 | Open | `1.0.0-alpha.8.9` | `prpl = 'prpl'` in `filetype.lua` + `test_filetype.vim`; follow up with `nvim-treesitter`. |
| `helix-editor/helix` | https://github.com/helix-editor/helix/pull/16631 | Open | `1.0.0-alpha.8.9` | `prpl-lsp` + `tree-sitter-prpl@v0.1.0` (`f40fb145`) + 5 Helix queries. |
| `zed-industries/extensions` | https://github.com/zed-industries/extensions/pull/8865 | Open | `1.0.0-alpha.8.9` | Submodule `extensions/prpl` → `thecharge/zed-prpl@v0.1.0` (`378fd3f3`); human maintainer replies required per `AI_POLICY.md`. |
| `CompilerBench/leaderboards` | https://github.com/CompilerBench/leaderboards/pull/81 | Open | `1.0.0-alpha.8.9` | Full 24-job fighter (`musl` 801 KB static + `c11` skins), 24/24 oracle & tests (52 ms cached), Docker + `arena.py` verified. |

## Table 2: Queued / Gated Ecosystem Targets

| Category | Target | Prerequisite Gate | Next Action (`8.9` / `1.0.0`) |
|---|---|---|---|
| **IDEs & Grammars** | TextMate grammar (`editors/gen_grammars.py`) | Fix double-quote bug; support backtick strings with PCRE-safe regexes. | Fix in `8.9`; verify against `examples/*.prpl` before Marketplace/Linguist work. |
| **IDEs & Grammars** | VS Code Marketplace & Open VSX (`prpl-lang`) | Backtick TextMate grammar fix, `128x128` icon, `CHANGELOG.md`, publisher namespace. | Publish via `vsce` and `ovsx` in `8.9`. |
| **IDEs & Grammars** | Standalone `thecharge/tree-sitter-prpl` | Published MIT repo at `v0.1.0` (`f40fb145`, 4/4 corpus tests + 5 queries validated). | Keep grammar & queries synced with language changes on `9.0`/`1.0.0`. |
| **IDEs & Grammars** | Helix (`helix-editor/helix`) | Submitted in PR `#16631` (pinned to `tree-sitter-prpl@f40fb145`). | Monitor upstream CI and review feedback. |
| **IDEs & Grammars** | Zed (`zed-industries/extensions`) | Published `thecharge/zed-prpl@v0.1.0` (`378fd3f3`) and submitted PR `#8865`. | Respond to upstream review comments in human voice per `AI_POLICY.md`. |
| **IDEs & Grammars** | Neovim (`neovim/neovim` + `nvim-treesitter`) | Filetype PR `#43709` submitted; `tree-sitter-prpl@v0.1.0` published. | Monitor `#43709`, then open `nvim-treesitter` parser PR. |
| **IDEs & Grammars** | GitHub Linguist (`github-linguist/linguist`) | `>= 2,000` non-fork `.prpl` files across unique repos (`-user:thecharge`), MIT PCRE grammar. | Track GitHub code search volume; submit once threshold is met. |
| **IDEs & Grammars** | Shiki (`shikijs/textmate-grammars-themes`) | Merged GitHub Linguist entry. | Submit `sources-grammars.ts` and `samples/prpl.sample` immediately after Linguist merges. |
| **Highlighters** | Pygments (`pygments/pygments`) | Submitted in PR `#3906` (`PrplLexer`, `2,078` tests passed). | Monitor upstream review for Sphinx, MkDocs, and LaTeX `minted` support. |
| **Highlighters** | highlight.js (`highlightjs/highlight.js`) | Standalone `thecharge/highlightjs-prpl` npm package from grammar template. | Publish npm package, then PR `SUPPORTED_LANGUAGES.md`. |
| **Highlighters** | Rouge (`rouge-ruby/rouge`) | Hand-authored Ruby lexer (no LLM-generated code per `LexerDevelopment.md`). | Author manually and submit `lib/rouge/lexers/prpl.rb` with visual sample. |
| **Highlighters** | PrismJS (`PrismJS/prism`) | Repo frozen for Prism v2 (`discussions/3531`). | Monitor v2 reopen; submit `components/prism-prpl.js` once PRs resume. |
| **Package Managers** | First-party Tap & Scoop (`Formula/prpl.rb`, `bucket/prpl.json`) | Real release SHA-256 checksums on release artifacts. | Populate real SHA-256s in `8.9` and test `brew`/`scoop` installs end-to-end. |
| **Package Managers** | WinGet (`microsoft/winget-pkgs`) | Submitted in PR `#525886` (`1.28.0` schema, real SHA-256). | Monitor WinGet validation pipeline and review feedback. |
| **Package Managers** | Arch AUR (`prpl-bin`) | Published Linux x86_64 and aarch64 release tarballs. | Publish `PKGBUILD` and `.SRCINFO` passing `namcap` in `8.9`. |
| **Package Managers** | Mise (`jdx/mise`) | Branch `thecharge/mise:feat/registry-prpl` pushed; upstream currently restricts external PRs. | Open PR from `feat/registry-prpl` once `jdx/mise` lifts interaction limits. |
| **Package Managers** | Snapcraft (`snapcraft.io`) | Classic confinement approval on Snapcraft Forum + real SHA-256s. | Request classic confinement in `8.9`; set `grade: stable` at `1.0.0`. |
| **Package Managers** | Nix (`NixOS/nixpkgs`) | Submitted in PR `#610520` (`pkgs/by-name/pr/prpl/package.nix`, `Cargo.lock`). | Monitor OfBorg build/review and bump hash on `1.0.0`. |
| **Package Managers** | Homebrew Core (`Homebrew/homebrew-core`) | Stable `1.0.0`, builds from source, `>= 75` stars (`>= 225` for self-submission). | Open PR only after `1.0.0` and star/fork notability thresholds are met. |
| **Package Managers** | Scoop Extras / Main (`ScoopInstaller`) | Stable `1.0.0` + `>= 100` stars (Extras) or `>= 500` stars (Main). | Maintain first-party `bucket/prpl.json` until star thresholds are met. |
| **Registries & Docs** | SchemaStore (`SchemaStore/schemastore`) | Unambiguous PRPL manifest filename and live schema URL on `prpl.sndv.xyz`. | Publish draft-2020-12 JSON Schema, then open SchemaStore PR. |
| **Registries & Docs** | DevDocs (`freeCodeCamp/devdocs`) | Upstream issue approval + explicit permissive docs license on `prpl.sndv.xyz`. | Open request issue at `1.0.0`, then submit Ruby scraper PR. |
| **Registries & Docs** | Compiler Explorer (`compiler-explorer`) | `--emit-asm` / LLVM IR support + `infra` install YAML + Monaco mode. | Submit `compiler-explorer` and `infra` PRs at `1.0.0`. |
| **Benchmarks** | `zupat/related_post_gen` | Submitted in PR `#645` (`related.prpl`, `prpl.Dockerfile`, verified via `scripts/verify.py`). | Monitor upstream review and bump SHA-256 on `1.0.0`. |
| **Benchmarks** | `kostya/benchmarks` | Submitted in PR `#528` (`matmul`, `base64`, Docker + Makefile). | Monitor review and add `brainfuck`, `json`, `primes` in follow-up PR. |
| **Benchmarks** | `CompilerBench/leaderboards` | Submitted in PR `#81` (24/24 oracle & tests, `musl` 801 KB + `c11`, Docker + `arena.py` PASS). | Monitor upstream arena run and bump SHA-256 on `9.0`/`1.0.0`. |
| **Benchmarks** | Benchmarks Game (`salsa.debian.org`) | Stable `1.0.0` with Debian/Ubuntu-reproducible native build. | Submit after `1.0.0` release. |
| **Community** | Rosetta Code (`Category:PRPL`) | 10+ `prpl test`-verified idiomatic solutions. | Create `Category:PRPL` page and publish 10+ tasks in `8.9`. |
| **Community** | Constrained-decoding report | Single-command reproducible dataset comparing unconstrained vs. `prpl.gbnf`. | Publish report in `8.9` and cross-link from `aallan/agentlanguages`. |
