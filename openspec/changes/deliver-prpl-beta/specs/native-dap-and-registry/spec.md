## ADDED Requirements

### Requirement: True suspended-state VM debugging in `prpl dap` (`Gap 37`)
`prpl dap` in `"mode": "vm"` (`crates/prpl-lsp/src/dap.rs`) SHALL execute statement-by-statement on a live paused VM frame and halt **before** executing the statement on the breakpointed line so future variables and side effects remain unexecuted until stepped (`next`, `stepIn`, `stepOut`, `continue`).

#### Scenario: VM DAP stop at line 2 preserves pending state (`B13b`)
- **WHEN** a DAP client sets a breakpoint on line 2 (`let beta = 32`) before lines 3–4 (`let total = ...; let cfg = ...`)
- **THEN** on the first `stopped` event at line 2, `variables` shows only bindings initialized before line 2 (`beta`, `total`, and `cfg` are NOT yet populated), stepping advances one line at a time updating locals accurately across loops and multiple files, and `disconnect` terminates cleanly with zero orphan processes.

### Requirement: C11 `#line` source mapping and native DWARF debugging in `prpl dap` (`Gap 15`)
The C11 backend SHALL emit `#line <prpl_line> "<prpl_file>"` directives when compiling with debug info (`prpl build -g`), and `prpl dap` SHALL support `"mode": "native"` by bridging DAP requests (`setBreakpoints`, `stackTrace`, `variables`, `next`, `stepIn`, `stepOut`, `continue`, `evaluate`, `disconnect`) to `gdb --interpreter=mi3` on Linux/Windows and `lldb-dap` on macOS ARM64 against the DWARF-annotated native binary, with consistent documentation across guides (`Gap 12`).

#### Scenario: Native DAP breakpoint matches VM stopped state across files and faults (`B13b`)
- **WHEN** a DAP client launches `prpl dap` with `{ "program": "app.prpl", "mode": "native" }`, sets breakpoints across line 2, line 12, and a multi-file call, and triggers a disconnect or failed launch
- **THEN** `prpl dap` stops at the exact `.prpl` lines with pending future state matching VM mode, exposes accurate caller frames and changing loop locals matching an external debugger, and leaves zero orphan child processes on detach or error.

### Requirement: Signed static git-backed package index under `sndv.xyz` (`Gap 15`, `Gap 33`)
`prpl-pkg` SHALL support resolving named packages (`dep = "^1.0"`) from a lightweight static JSON/NDJSON index hosted at `https://prpl.sndv.xyz/registry/` (configurable via `[registries]` in `pkg.toml`), with SHA-256 content digests, Git commit pinning, offline mirror fallback, Ed25519/Sigstore index verification, documented trusted signing identity, key rotation, and rollback drills.

#### Scenario: Resolving, verifying, and rejecting tampered `sndv.xyz` index entries (`B12h`)
- **WHEN** a consumer resolves a dependency from `https://prpl.sndv.xyz/registry/`, clears the producer tree, rebuilds offline, and negative controls alter the index, archive, cached bytes, or revoke the signing key
- **THEN** valid signed packages resolve deterministically via MVS into `prpl.lock` and rebuild offline with identical output, while any tampered index/archive/cache or revoked signature fails non-zero before execution.
