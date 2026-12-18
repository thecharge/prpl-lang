# PRPL Language Support for VS Code

This zero-dependency extension connects VS Code to the `prpl lsp` language server.
It provides TextMate syntax highlighting, diagnostics, spell checks, completions, hover, definitions, formatting, and rename.

## Install Locally

Link the extension folder into your VS Code extensions directory:

```bash
ln -s "$PWD/editors/vscode-prpl" "$HOME/.vscode/extensions/prpl-lang"
```

Reload VS Code (`Developer: Reload Window`) and open any `.prpl` file.

## Configure the `prpl` Binary Path

The extension searches absolute PATH entries outside open workspaces.
To select a compiler for editing and debugging, set its absolute path in your user settings.

```json
{
  "prpl.serverPath": "/path/to/prpl"
}
```
