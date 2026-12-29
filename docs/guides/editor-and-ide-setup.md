# Installation, Editor, Browser IDE, and AI Agent Setup

Install PRPL on Linux, macOS, or Windows, connect your editor to `prpl lsp`, or run directly in the Browser IDE.

## 1. Install PRPL

### Linux (`x86_64` and `aarch64`)

Run the SHA-256 verified shell installer, or install with Homebrew or Snap.

```bash
# SHA-256 verified shell installer
curl -fsSL https://github.com/thecharge/prpl-lang/releases/download/v1.0.0-alpha.8.8/install.sh | bash
export PATH="$HOME/.local/bin:$PATH"

# Or Homebrew on Linux
brew tap thecharge/prpl-lang https://github.com/thecharge/prpl-lang.git
brew install thecharge/prpl-lang/prpl

# Or Snapcraft (classic confinement)
snap install prpl --classic
```

### macOS (Apple Silicon `arm64` and Intel `x86_64`)

Install PRPL with the official Homebrew tap.

```bash
brew tap thecharge/prpl-lang https://github.com/thecharge/prpl-lang.git
brew install thecharge/prpl-lang/prpl
```

### Windows (`x86_64` and `arm64`)

Install PRPL with PowerShell, Scoop, or Winget.

```powershell
# PowerShell SHA-256 verified installer
irm https://github.com/thecharge/prpl-lang/releases/download/v1.0.0-alpha.8.8/install.ps1 | iex

# Or Scoop
scoop bucket add prpl https://github.com/thecharge/prpl-lang
scoop install prpl/prpl

# Or Winget
winget install thecharge.prpl
```

### Build From Source

Build `prpl` on any supported host with Rust 1.88+, CMake 3.20+, and a C++ compiler.
Install Zig 0.14+ if you want static musl Linux binaries from `prpl build`.

```bash
git clone --depth 1 --branch v1.0.0-alpha.8.8 https://github.com/thecharge/prpl-lang.git
cd prpl-lang
cargo build --release --locked -p prpl-cli
./target/release/prpl --version
```

### Verify Your Installation

Check the compiler version and build metadata.

```bash
prpl --version
prpl about
```

## 2. Visual Studio Code

PRPL ships a zero-dependency VS Code extension in `editors/vscode-prpl/`.
It bundles TextMate syntax highlighting, live `prpl lsp` integration, and `prpl dap` debugging.

Link the extension into your VS Code extensions folder and reload the window:

```bash
ln -s "$PWD/editors/vscode-prpl" "$HOME/.vscode/extensions/prpl-lang"
```

Configure the compiler path and quality level in VS Code user settings:

```json
{
  "prpl.serverPath": "/path/to/prpl",
  "prpl.level": 3
}
```

Key VS Code capabilities powered by `prpl lsp` and `prpl dap`:

- Live diagnostics (`E001`–`E054`) and offline spell checks (`W001`–`W010`).
- Hover docs from the embedded knowledge base, go-to-definition, document symbols, and formatting.
- Safe cross-file rename that rejects ambiguous edits or accidental variable capture.
- One-click `E003` quick-fix that adds `mut` to an immutable binding.
- Press `F5` on any `.prpl` file to debug with breakpoints, stack frames, and variable watches.

## 3. Neovim and Vim

### Neovim (0.11+ Native LSP and Fallback)

Load `editors/neovim/prpl.lua` from `~/.config/nvim/init.lua`.
The script registers the `prpl` filetype, locates `prpl`, and attaches `prpl lsp` for `pkg.toml`, `prpl.lock`, or `.git` roots.

```lua
-- ~/.config/nvim/init.lua
dofile("/path/to/prpl-lang/editors/neovim/prpl.lua")
```

### Vim 9 (`vim-lsp`)

Source `editors/vim/prpl.vim` from `~/.vimrc` to enable filetype detection, 4-space indentation, and `prpl lsp`.

```vim
source /path/to/prpl-lang/editors/vim/prpl.vim
```

## 4. `tree-sitter` and TextMate Grammar Generation

PRPL generates both TextMate (`editors/textmate/`) and `tree-sitter` (`editors/tree-sitter/`) grammars from the canonical `tests/grammar/prpl.gbnf` specification.
Check that all generated grammars match the canonical grammar:

```bash
python3 editors/gen_grammars.py --check
```

Run `python3 editors/gen_grammars.py` without `--check` to regenerate grammars after editing `tests/grammar/prpl.gbnf`.

## 5. Browser IDE Walkthrough (`ide/index.html`)

Open the Browser IDE online or serve `site/` locally without any backend server:

```bash
python3 -m http.server 8090 --directory site
# Open http://localhost:8090/ide/index.html
```

- **Two WebAssembly Engines**: Switch between **Rust Tier-0 VM (WASM)** and **Browser WASM-JIT (`wasm-lite` / `WebAssembly.compile`)**. Inspect generated WebAssembly text in the **WAT / WASM-JIT** tab.
- **Core Toolbar**: Run **Check**, **Fmt**, **Test** (tree and slab memory), and **Prove** (Z3 verification).
- **Tools & Options Drawer**: Run **Coverage**, **Fix**, **Mutate**, **Shake**, **Sec**, **Profile**, and **AST**. Select language level `1`, `2`, or `3`.
- **Shareable URLs**: Click **Share** to encode a single file with `#code=<base64url>&level=<1|2|3>` or load multi-file bundles with `#files=<base64url>&level=<1|2|3>`.
- **Offline Capability**: Every asset loads from static local files with zero external network calls.

## 6. AI Coding Agent Setup

Point any coding agent at the canonical PRPL setup runbook:

- **Setup Runbook**: `https://prpl.sndv.xyz/setup.txt` — detects OS and CPU architecture, installs or upgrades PRPL, and verifies toolchain health.
- **Compact Index**: `https://prpl.sndv.xyz/llms.txt` — lists all modular agent skills and core syntax.
- **Modular `<= 500`-Token `SKILL.md` Modules**: Load only the skills your task needs:
  - `https://prpl.sndv.xyz/skills/prpl-programming/SKILL.md`
  - `https://prpl.sndv.xyz/skills/prpl-syntax-types/SKILL.md`
  - `https://prpl.sndv.xyz/skills/prpl-stdlib/SKILL.md`
  - `https://prpl.sndv.xyz/skills/prpl-agent-authoring/SKILL.md`
  - `https://prpl.sndv.xyz/skills/prpl-agent-verify-loop/SKILL.md`
- **Machine-Readable Specs**: `https://prpl.sndv.xyz/prpl.gbnf` and `https://prpl.sndv.xyz/docs/kb.json`.

Run the standard verification loop on every agent-authored change:

```bash
prpl fmt --check .
prpl check --level 3 --json .
prpl test --level 3 --json .
prpl prove .
prpl sec --json .
```
