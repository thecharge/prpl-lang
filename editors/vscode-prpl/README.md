# PRPL Language Support for VS Code

This zero-dependency extension connects VS Code to the `prpl lsp` language server.
It provides TextMate syntax highlighting, diagnostics, spell checks, completions, hover, definitions, formatting, and rename.

## Install Locally

Link the extension folder into your VS Code extensions directory:

```bash
ln -s "$PWD/editors/vscode-prpl" "$HOME/.vscode/extensions/prpl-lang"
```

Reload VS Code (`Developer: Reload Window`) and open any `.prpl` file.

## Editing a package

Save a type definition to refresh diagnostics in other open files from the same package.
For an immutable binding, apply the E003 quick fix. It adds `mut` and keeps the original value.
Rename checks the selected binding. It declines ambiguous edits and names that would capture another binding.
The server uses full document updates with UTF-16 columns. It ignores late versions and ranged updates.
VS Code starts at level 2. The CLI defaults to level 1 when the package omits its level.
Set `prpl.level` in VS Code to match your package or the CLI flag `--level`.
Hovering over `Eytzinger` in a comment displays the embedded search lesson, even outside the project.

## Configure the `prpl` Binary Path

The extension searches absolute PATH entries outside open workspaces.
To select a compiler for editing and debugging, set its absolute path in your user settings.

```json
{
  "prpl.serverPath": "/path/to/prpl"
}
```
