# PRPL Language Support for VS Code

This zero-dependency extension connects VS Code to the `prpl lsp` language server.
It provides TextMate syntax highlighting, diagnostics, spell checks, completions, hover, definitions, formatting, and rename.

## Install Locally

Link the extension folder into your VS Code extensions directory:

```bash
ln -s "$PWD/editors/vscode-prpl" "$HOME/.vscode/extensions/prpl-lang-1.0.0-alpha.3"
```

Reload VS Code (`Developer: Reload Window`) and open any `.prpl` file.

## Configure the `prpl` Binary Path

The extension searches `target/release/prpl`, `target/debug/prpl`, and `prpl` on `PATH` automatically.
To pin an explicit binary path, add this setting to `.vscode/settings.json`:

```json
{
  "prpl.serverPath": "/path/to/prpl"
}
```
