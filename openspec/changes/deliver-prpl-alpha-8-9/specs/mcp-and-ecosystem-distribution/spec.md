## ADDED Requirements

### Requirement: Built-in read-only MCP server with workspace root jail
`prpl mcp --root <dir>` (`crates/prpl-mcp`, `#![forbid(unsafe_code)]`) SHALL expose read-only compiler, hypergraph, proof, and LSP query tools and resources over NDJSON JSON-RPC 2.0 stdio with canonicalized root-jail enforcement and timeout/payload caps.

#### Scenario: Path traversal outside workspace root is rejected
- **WHEN** an MCP client invokes `prpl_check` with a path escaping `--root` via `..` or a symlink
- **THEN** the server returns JSON-RPC error `-32602` without reading files outside the root

### Requirement: Cross-editor grammars and zero-budget multi-registry distribution
PRPL SHALL ship PCRE-clean TextMate highlighting (with unified backtick strings), standalone `tree-sitter-prpl` + Zed WASM + Helix/Neovim/Mason support, and automated `$0` distribution manifests (`Formula/prpl.rb`, `bucket/prpl.json`, WinGet, `flake.nix`, AUR, GHCR, Mise, Snap) with real release SHA-256 digests.

#### Scenario: Packaging manifest check rejects placeholder checksums
- **WHEN** `render_package_manifests.py --check` runs against release manifests
- **THEN** all manifests validate with real 64-hex SHA-256 digests and zero placeholders
