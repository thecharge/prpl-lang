# Editor and Language Server Setup (VS Code, Neovim, Vim)

`doc_gen_e2e` verifies this guide against the editor packages in `editors/`.
PRPL ships one built-in stdio Language Server Protocol binary (`prpl lsp`).

## Workspace and Multi-File Discovery

`prpl lsp` walks upward from any open `.prpl` file to find `pkg.toml` or `prpl.lock`.
All sibling `.prpl` modules and workspace packages index together for hover, definitions, and rename.

## Visual Studio Code

Link the zero-dependency extension folder into VS Code and reload the window.

```bash
ln -s "$PWD/editors/vscode-prpl" "$HOME/.vscode/extensions/prpl-lang-1.0.0-alpha.1"
```

Pin a custom binary path in `.vscode/settings.json` if needed:

```json
{
  "prpl.serverPath": "/path/to/prpl"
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
