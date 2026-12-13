## ADDED Requirements

### Requirement: C11 `#line` source mapping and native DWARF debugging in `prpl dap`
The C11 backend SHALL emit `#line <prpl_line> "<prpl_file>"` directives when compiling with debug info (`prpl build -g`), and `prpl dap` SHALL support `"mode": "native"` in addition to `"mode": "vm"` by bridging DAP requests (`setBreakpoints`, `stackTrace`, `variables`, `next`, `stepIn`, `continue`, `evaluate`) to `gdb --interpreter=mi3` or `lldb-dap` against the DWARF-annotated native binary.

#### Scenario: Native DAP breakpoint hits exact `.prpl` line in compiled C11 binary
- **WHEN** a DAP client launches `prpl dap` with `{ "program": "app.prpl", "mode": "native" }` and sets a breakpoint on line 12 of `app.prpl`
- **THEN** `prpl dap` compiles `app.prpl` with `-g` and `#line` source mapping, stops at line 12 of `app.prpl` inside the native executable, reports PRPL stack frames and local variables, and cleanly terminates on `disconnect`.

### Requirement: Signed static git-backed package index under `sndv.xyz`
`prpl-pkg` SHALL support resolving named packages (`dep = "^1.0"`) from a lightweight static JSON/NDJSON index hosted at `https://prpl.sndv.xyz/registry/` (configurable via `[registries]` in `pkg.toml`), with SHA-256 content digests, Git commit pinning, offline mirror fallback, and Ed25519/Sigstore index verification.

#### Scenario: Resolving a package by name and SemVer from static `sndv.xyz` index
- **WHEN** a project declares a dependency under `[registries] default = "https://prpl.sndv.xyz/registry/"` and runs `prpl lock` or `prpl build`
- **THEN** `prpl-pkg` fetches the index entry, verifies the manifest & tarball/git SHA-256 digest, resolves MVS versions deterministically, caches locally in `.prpl-cache/`, and records exact hashes in `prpl.lock`.
