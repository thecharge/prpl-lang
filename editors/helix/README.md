# PRPL for Helix

## Setup

1. Append [languages.toml](languages.toml) to `~/.config/helix/languages.toml`.
2. Copy the Tree-sitter highlight queries:

```bash
mkdir -p ~/.config/helix/runtime/queries/prpl
cp editors/tree-sitter/queries/highlights.scm ~/.config/helix/runtime/queries/prpl/highlights.scm
```

3. Build the Tree-sitter grammar and verify LSP health:

```bash
hx --grammar fetch
hx --grammar build
hx --health prpl
```
