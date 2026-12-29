"""Landing page samples loaded directly from tested PRPL examples."""

from __future__ import annotations

from html import escape

from distribution import install_commands, load_distribution, release_tag_url, site_url
from prpl_highlight import highlight_prpl
from site_sources import ROOT

SHOWCASE_DIR = ROOT / "examples" / "site_showcase"

EXAMPLES = (
    (
        "tab-api",
        "Web",
        "Validate users, serve OpenAPI and count failed HTTP requests.",
        SHOWCASE_DIR / "api_crud_metrics" / "api_crud_metrics.prpl",
        "guides/http-services.html",
        "Web API Guide",
    ),
    (
        "tab-safe",
        "Math",
        "Solve quadratic equations and filter complex roots within 4 MB.",
        SHOWCASE_DIR / "quadratic_math" / "quadratic_math.prpl",
        "PRPL-Syntax.html",
        "Syntax Guide",
    ),
    (
        "tab-data",
        "Lazy",
        "Stream JSONL orders, skip invalid rows and sum exact Decimal amounts.",
        SHOWCASE_DIR / "lazy_jsonl_data" / "lazy_jsonl_data.prpl",
        "benchmarks.html",
        "See Benchmarks",
    ),
    (
        "tab-mcu",
        "ESP32",
        "Encode ESP32-C61 GPIO8 WS2812B NeoPixel frames and GPIO9 BOOT override.",
        SHOWCASE_DIR / "esp32c61_neopixel" / "esp32c61_neopixel.prpl",
        "guides/mcu-esp32c61.html",
        "ESP32-C61 Guide",
    ),
)


def showcase_projects():
    for _, label, _, source, *_ in EXAMPLES:
        files = {path.name: path.read_text(encoding="utf-8") for path in (source, source.with_name("pkg.toml"))}
        if source.stem == "lazy_jsonl_data":
            files["orders.jsonl"] = source.with_name("orders.jsonl").read_text(encoding="utf-8")
        yield {
            "id": source.stem,
            "name": f"Showcase · {label}",
            "default_file": source.name,
            "default_level": 2,
            "files": files,
        }


def render_intro() -> str:
    dist = load_distribution()
    cmds = install_commands(dist)
    version = escape(dist.version)
    repo_url = escape(dist.repository, quote=True)
    tag_url = escape(release_tag_url(dist), quote=True)
    return f"""\
    <section class="home-intro home-intro-code">
      <div class="intro-copy">
        <span class="eyebrow">{escape(dist.display_name)} v{version} · {escape(dist.license_name)}</span>
        <h1>Fast, safe software without a garbage collector.</h1>
        <p>PRPL reads like a scripting language and compiles to a single native binary. Enjoy predictable memory, built-in tests, and zero GC pauses.</p>
        <div class="hero-actions">
          <a class="btn-primary" href="ide/index.html">Try PRPL in Browser IDE →</a>
          <a class="btn-secondary" href="guides/types-and-conversions.html">Explore Types &amp; Units</a>
          <a class="btn-secondary" href="PRPL-Syntax.html">Syntax Cheat Sheet</a>
          <a class="btn-secondary" href="{repo_url}" target="_blank" rel="noopener">GitHub ↗</a>
        </div>
        <div class="hero-install">
          <span class="install-label">Install to <code>~/.local/bin/prpl</code> (Linux x86_64 · SHA-256 checked) · <a href="README.html#install-and-hello-world">Install guide</a> · <a href="guides/building-from-source.html">Build from source</a></span>
          <pre><code>{escape(cmds["posix_curl"])}</code></pre>
        </div>
        <div class="hero-cross" role="group" aria-label="Cross-platform installers">
          <input class="cross-radio" type="radio" name="cross-os" id="os-brew" checked>
          <input class="cross-radio" type="radio" name="cross-os" id="os-scoop">
          <input class="cross-radio" type="radio" name="cross-os" id="os-ps1">
          <div class="cross-bar">
            <span class="install-label">More platforms · <a href="{tag_url}" target="_blank" rel="noopener">All release binaries ↗</a></span>
            <div class="cross-tabs">
              <label class="cross-tab" for="os-brew">macOS / Brew</label>
              <label class="cross-tab" for="os-scoop">Windows Scoop</label>
              <label class="cross-tab" for="os-ps1">Windows PowerShell</label>
            </div>
          </div>
          <div class="cross-pane cross-0"><pre><code>{escape(cmds["homebrew"])}</code></pre></div>
          <div class="cross-pane cross-1"><pre><code>{escape(cmds["scoop"])}</code></pre></div>
          <div class="cross-pane cross-2"><pre><code>{escape(cmds["windows_ps1"])}</code></pre></div>
        </div>
        <div class="hero-agent">
          <span class="install-label">Or tell your AI model to set up &amp; learn PRPL · <a href="setup.txt">setup.txt</a> · <a href="llms.txt">llms.txt</a> · <a href="skills/prpl-programming/SKILL.md">Agent Skills</a></span>
          <pre><code>{escape(cmds["agent_prompt"])}</code></pre>
        </div>
      </div>
{render_code_poster()}
    </section>"""


def render_code_poster() -> str:
    radios = []
    labels = []
    panes = []
    for idx, (tid, tab_label, caption, src_path, doc_href, doc_text) in enumerate(
        EXAMPLES
    ):
        checked = " checked" if idx == 0 else ""
        code = src_path.read_text(encoding="utf-8").strip()
        radios.append(
            f'<input class="poster-radio" type="radio" name="sample" id="{tid}"{checked}>'
        )
        labels.append(f'<label class="poster-tab" for="{tid}">{tab_label}</label>')
        highlighted = highlight_prpl(code)
        panes.append(
            f"""\
        <div class="poster-pane pane-{idx}">
          <div class="poster-caption">{caption}</div>
          <div class="poster-code-wrap" tabindex="0" role="region" aria-label="{tab_label} source">
            <pre><code class="language-prpl">{highlighted}</code></pre>
          </div>
          <div class="poster-foot">
            <a class="poster-link" href="ide/index.html#project={src_path.stem}">Open in Browser IDE →</a>
            <a class="poster-doc" href="{doc_href}">{doc_text}</a>
          </div>
        </div>"""
        )
    return (
        '      <div class="code-poster" role="group" aria-label="PRPL code examples">\n'
        + "\n".join(f"        {r}" for r in radios)
        + '\n        <div class="poster-bar">\n'
        + '          <span class="poster-dots" aria-hidden="true"><i></i><i></i><i></i></span>\n'
        + '          <div class="poster-tabs">\n'
        + "\n".join(f"            {l}" for l in labels)
        + "\n          </div>\n"
        + "        </div>\n"
        + "\n".join(panes)
        + "\n      </div>"
    )


def render_setup_txt() -> str:
    dist = load_distribution()
    cmds = install_commands(dist)
    version = dist.version
    return f"""# {dist.display_name} v{version} — AI Agent Setup & Learning Runbook
# Canonical URL: {site_url(dist, 'setup.txt')}

Follow these steps in order to check, install or upgrade, verify, and learn PRPL without context bloat.

## 1. Detect OS, Architecture & Existing PRPL Version

First detect the host OS and CPU architecture, and check if `prpl` is already installed:
- POSIX (Linux / macOS / BSD):
    uname -s && uname -m && (command -v prpl && prpl --version || echo "NOT_INSTALLED")
- Windows (PowerShell):
    $PSVersionTable.OS; [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture; (Get-Command prpl -ErrorAction SilentlyContinue) && prpl --version

- Expected version: `prpl {version}`
- If `prpl` is already installed and matches `prpl {version}`, skip Step 2.
- If `prpl` is missing or older than `{version}`, follow the branch in Step 2 that matches the detected OS and architecture.

## 2. Install or Upgrade PRPL (Auto-Select by Detected OS & Arch)

- **Linux (`x86_64` / `aarch64`)** — SHA-256 verified installer (or Homebrew / Snap):
    {cmds["posix_curl"]}
    export PATH="$HOME/.local/bin:$PATH"
    # Or: {cmds["homebrew"]}

- **macOS (`arm64` Apple Silicon / `x86_64`)** — Homebrew tap (recommended) or `install.sh`:
    {cmds["homebrew"]}

- **Windows (`x86_64` / `arm64`)** — PowerShell SHA-256 installer, Scoop, or Winget:
    {cmds["windows_ps1"]}
    # Or: {cmds["scoop"]}
    # Or: {cmds["winget"]}

- **BSD / ARMv7 / RISC-V64 / fallback** — Build from source (Rust 1.85+):
    {cmds["git_clone"]}
    cd {dist.repo} && cargo build --release --locked -p prpl-cli

## 3. Verify Toolchain Health

Run:
  prpl --version
  prpl about

Confirm `prpl --version` reports `prpl {version}` and exits `0`.

## 4. Learn PRPL (Modular <=500-Token Agent Skills)

Fetch the compact index first:
  {site_url(dist, 'llms.txt')}

Then load ONLY the skills needed for your task (each skill is <=500 tokens):
- Starter & quickstart:  {site_url(dist, 'skills/prpl-programming/SKILL.md')}
- Syntax & Level 3 types: {site_url(dist, 'skills/prpl-syntax-types/SKILL.md')}
- Agent authoring rules: {site_url(dist, 'skills/prpl-agent-authoring/SKILL.md')}
- Verification loop:     {site_url(dist, 'skills/prpl-agent-verify-loop/SKILL.md')}
- Standard library:      {site_url(dist, 'skills/prpl-stdlib/SKILL.md')}
- Canonical grammar:     {site_url(dist, 'prpl.gbnf')}
- Embedded hover KB:     {site_url(dist, 'docs/kb.json')}

## 5. Standard Authoring & Verification Loop

Before editing any PRPL project:
1. Read `pkg.toml` (`level`, `[capabilities]`, `[compliance]`, `[ui]`) and run `prpl sig .`.
2. Write mutation-free Level 3 PRPL using `std/*` modules and `assets/ui/` design tokens.
3. Verify every change with:
     prpl fmt --check .
     prpl check --level 3 --json .
     prpl test --level 3 --json .
     prpl prove .
     prpl sec --json .

## 6. Editor Syntax Highlighting & LSP (`prpl lsp`)

- **Language Server (LSP)**: run `prpl lsp` over stdio (hover KB, diagnostics, `E003` code actions, cross-file rename).
- **VS Code**: install/load `editors/vscode-prpl/` (bundles TextMate grammar + `prpl lsp`).
- **Vim / Neovim**: source `editors/vim/prpl.vim` or `editors/neovim/prpl.lua` (attaches `prpl lsp`).
- **TextMate & Tree-sitter grammars**: generated from `tests/grammar/prpl.gbnf` via `python3 editors/gen_grammars.py --check`.
"""

