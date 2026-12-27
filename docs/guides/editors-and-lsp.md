# Editor, LSP, and DAP Debugger Setup (VS Code, Neovim, Vim)

`doc_gen_e2e` verifies this guide against the editor packages in `editors/`.
PRPL ships one built-in stdio Language Server (`prpl lsp`) and one Debug Adapter (`prpl dap`).

## Workspace and Multi-File Discovery

Open your package folder and a PRPL file.
Request completion after a typed row and a dot to see its fields.
Save a type definition to refresh diagnostics in other open files from the same package.
For an immutable binding, apply the E003 quick fix. It adds `mut` and keeps the original value.
Rename checks the selected binding. It declines ambiguous edits and names that would capture another binding.
The server uses full document updates with UTF-16 columns. It ignores late versions and ranged updates.
VS Code starts at level 2. The CLI defaults to level 1 when the package omits its level.
Set `prpl.level` in VS Code to match your package or the CLI flag `--level`.
Hovering over `Eytzinger` in a comment displays the embedded search lesson, even outside the project.

## Visual Studio Code (LSP + DAP Debugging)

Link the zero-dependency extension folder into VS Code and reload the window.

```bash
ln -s "$PWD/editors/vscode-prpl" "$HOME/.vscode/extensions/prpl-lang"
```

The extension searches absolute PATH entries outside open workspaces.
To select a compiler for editing and debugging, set its absolute path in your user settings.

```json
{
  "prpl.serverPath": "/path/to/prpl"
}
```

Press `F5` on any `.prpl` file to launch `prpl dap` with breakpoints, variables, and watch expressions.

```json
{
  "type": "prpl",
  "request": "launch",
  "name": "Debug current PRPL file",
  "program": "${file}"
}
```

## Neovim (0.11+ Native LSP and Fallback)

Copy or load `editors/neovim/prpl.lua` from your Neovim configuration.

```lua
-- ~/.config/nvim/init.lua
dofile("/path/to/prpl-lang/editors/neovim/prpl.lua")
```

## Vim 9 (`vim-lsp`)

Source `editors/vim/prpl.vim` from `~/.vimrc` to enable filetype detection and `prpl lsp`.

```vim
source /path/to/prpl-lang/editors/vim/prpl.vim
```

## Verified Capabilities

- Diagnostics (`E001`–`E054`, `W001`–`W010` offline spell checking).
- Keyword, built-in, `std/*`, and workspace symbol completions.
- Hover docs, go-to-definition, document symbols, code actions, formatting, and rename.
- Stdio DAP debugger (`prpl dap`): breakpoints, stepping, stack frames, variables, and `evaluate`.
