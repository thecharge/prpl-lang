"""Build the live PRPL-in-WASM Design System, Day-0 Kit & btop TUI Studio (`site/design-system.html`)."""

from __future__ import annotations

import json
import re
from pathlib import Path
from prpl_highlight import highlight_prpl


def brand_css(root: Path) -> str:
    """Resolve the site palette and motion from the same DTCG files as the design lab."""
    package = root / "examples/design_tokens_tui"
    resolver = json.loads((package / "brand.resolver.json").read_text(encoding="utf-8"))
    source, = resolver["sets"]["core"]["sources"]
    tokens = json.loads((package / source).read_text(encoding="utf-8"))
    theme = resolver["modifiers"]["theme"]["default"]
    roles = {"paper": "paper", "bg": "surface", "ink": "text", "accent": "accent",
             "blue": "blue", "sage": "sage", "red": "red", "violet": "violet"}
    colors = {role: tokens["color"][name][theme] for role, name in roles.items()}
    colors["surface"] = tokens["color"]["surface"]["panel"]
    lines = [":root {"]
    for role, token in colors.items():
        color = token["$value"]["hex"]
        if not re.fullmatch(r"#[a-fA-F0-9]{6}", color):
            raise ValueError(f"Invalid color for {role}")
        lines.append(f"  --c-{role}: {color};")
    for speed in ("fast", "base", "slow"):
        duration = tokens["motion"]["duration"][speed]["$value"]
        if duration["unit"] != "ms" or type(duration["value"]) is not int or duration["value"] < 0:
            raise ValueError(f"Invalid duration for {speed}")
        lines.append(f"  --duration-{speed}: {duration['value']}ms;")
    return "\n".join([*lines, "}", ""])


def build_design_system_html(root: Path) -> tuple[str, list[tuple[int, str, str]]]:
    example_src = (root / "examples/design_tokens_tui/main.prpl").read_text(encoding="utf-8")
    display_src = example_src.replace("\x1b", "\\x1b")
    highlighted = highlight_prpl(display_src)

    toc = [
        (2, "live-multi-target-lab", "Live btop TUI & Multi-Target Studio"),
        (2, "spring-physics-playground", "Animated Spring Physics & Math Lab"),
        (2, "color-wcag-rgb565", "sndv.xyz Palette, WCAG 2.2 & RGB565"),
        (2, "z3-proof-certificates", "Formal Z3 SMT Proof Certificates"),
        (2, "prpl-source-contract", "Runnable PRPL Experience Contract"),
    ]

    body = f"""
<section class="hero" style="padding:0 0 1.25rem">
  <span class="kicker">Day-0 Kit · PRPL WASM</span>
  <h1>One Typed Contract for TUI, Web, Desktop, Mobile &amp; Embedded</h1>
  <p class="lead">Runs <code>examples/design_tokens_tui/main.prpl</code> live in Rust WebAssembly. Zero duplicated JS math, zero waivers, four Z3 proofs.</p>
  <div class="hero-actions">
    <a class="btn-primary" href="ide/index.html">Open in Browser IDE</a>
    <a class="btn-secondary" href="pulse.html">Open PRPL Pulse</a>
    <a class="btn-secondary" href="event-horizon.html">Event Horizon TUI</a>
    <a class="btn-secondary" href="guides/design-system-and-tui.html">TUI &amp; Day-0 Guide</a>
  </div>
</section>

<div id="prpl-design-lab" class="ds-lab" tabindex="0" aria-label="PRPL Design System Interactive Studio">
  <h2 id="live-multi-target-lab">Live btop TUI &amp; Multi-Target Studio</h2>
  <p>Drive the Smart Climate Controller with mouse or keyboard shortcuts. Every frame renders live from PRPL inside WebAssembly.</p>

  <div class="ds-control-deck">
    <div class="ds-toolbar" role="toolbar" aria-label="Target platform">
      <button type="button" class="btn-secondary on" aria-pressed="true" data-action="target" data-val="tui">1 · TUI (btop)</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="target" data-val="web">2 · Web CSS</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="target" data-val="desktop">3 · Desktop Slint</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="target" data-val="lvgl">4 · MCU LVGL</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="target" data-val="micro">5 · CH32V003 1-bit</button>
    </div>

    <div class="ds-toolbar" role="toolbar" aria-label="Screen and environmental axes">
      <button type="button" class="btn-secondary on" aria-pressed="true" data-action="screen" data-val="control">Control</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="screen" data-val="settings">Settings</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="screen" data-val="reset">Reset Dialog</button>
      <button type="button" class="btn-secondary" data-action="theme">Theme [t]</button>
      <button type="button" class="btn-secondary" data-action="contrast">Contrast [c]</button>
      <button type="button" class="btn-secondary" data-action="motion">Motion</button>
      <button type="button" class="btn-secondary" data-action="locale">EN / BG [l]</button>
    </div>

    <div class="ds-toolbar" role="toolbar" aria-label="Climate intents">
      <button type="button" class="btn-secondary" data-action="temp-dn">− 1 °C [-]</button>
      <button type="button" class="btn-secondary" data-action="temp-up">+ 1 °C [+]</button>
      <button type="button" class="btn-secondary" data-action="eco">Eco [e]</button>
      <button type="button" class="btn-secondary" data-action="mode">Mode [m]</button>
      <button type="button" class="btn-secondary" data-action="confirm-reset">Confirm Reset</button>
    </div>
  </div>

  <div class="ds-split">
    <div class="ds-term-window">
      <div class="ds-term-bar">
        <span class="ds-dot ds-dot-red"></span>
        <span class="ds-dot ds-dot-amber"></span>
        <span class="ds-dot ds-dot-sage"></span>
        <span id="ds-term-title" class="ds-term-title">prpl run examples/design_tokens_tui/main.prpl · WASM</span>
      </div>
      <div id="ds-target-preview" aria-live="polite"></div>
    </div>
    <pre id="ds-semantics-out" class="ds-sem-box" aria-label="Generated ARIA and AccessKit semantics tree"></pre>
  </div>

  <h2 id="spring-physics-playground">Animated Spring Physics &amp; Math Lab</h2>
  <p>Watch the harmonic oscillator respond live from PRPL WASM samples. Click Play Spring to see full, reduced, or instant motion.</p>
  <div class="ds-toolbar">
    <button type="button" class="btn-primary" data-action="play-spring">Play Spring</button>
    <button type="button" class="btn-secondary" data-action="preset-spring" data-val="default">Standard (k=700, ζ=0.9)</button>
    <button type="button" class="btn-secondary" data-action="preset-spring" data-val="expressive">Expressive (k=800, ζ=0.6)</button>
    <label>Stiffness k <input id="ds-k" type="range" min="100" max="1200" step="20" value="700"></label>
    <label>Damping ζ <input id="ds-zeta" type="range" min="0.3" max="1.2" step="0.05" value="0.9"></label>
  </div>
  <div class="ds-spring-stage">
    <div class="ds-puck-track" aria-hidden="true">
      <div id="ds-spring-puck" class="ds-puck"></div>
    </div>
    <svg id="ds-spring-svg" viewBox="0 0 430 156" role="img" aria-label="Damped spring response curve" style="width:100%;max-width:560px;height:auto;display:block;margin:0.5rem 0"></svg>
  </div>
  <p id="ds-spring-stats" class="muted" aria-live="polite"></p>
  <pre id="ds-spring-lut" class="ds-sem-box"></pre>

  <h2 id="color-wcag-rgb565">sndv.xyz Palette, WCAG 2.2 &amp; RGB565</h2>
  <p>Slide alpha to inspect Porter-Duff compositing and WCAG 2.2 ratios. GPU WGSL and CPU fallback produce identical RGB565 output.</p>
  <div class="ds-toolbar">
    <label>Accent Alpha α <input id="ds-alpha" type="range" min="0.2" max="1.0" step="0.05" value="0.75"></label>
  </div>
  <div id="ds-palette-strip" class="ds-palette-strip" aria-label="Active sndv.xyz color tokens"></div>
  <div id="ds-contrast-swatch" class="ds-swatch" aria-live="polite"></div>
  <p id="ds-contrast-out" class="muted"></p>
</div>

<h2 id="z3-proof-certificates">Formal Z3 SMT Proof Certificates</h2>
<p>Every invariant below is checked mathematically by vendored Z3 before execution.</p>
<div class="ds-proof-grid">
  <div class="ds-proof-card"><span class="ds-proof-badge">PROVED</span><strong>RGB565 16-Bit Bounds</strong><p>Every 8-bit RGB channel quantizes cleanly inside 0..65535.</p></div>
  <div class="ds-proof-card"><span class="ds-proof-badge">PROVED</span><strong>Climate Slider Range</strong><p>Target temperature clamps strictly inside 16..30 °C.</p></div>
  <div class="ds-proof-card"><span class="ds-proof-badge">PROVED</span><strong>Spring Stability</strong><p>Positive stiffness, damping, and mass stay physically stable.</p></div>
  <div class="ds-proof-card"><span class="ds-proof-badge">PROVED</span><strong>WCAG 2.3.1 Flash Limit</strong><p>Any animation above 3 flashes per second is rejected.</p></div>
</div>

<h2 id="prpl-source-contract">Runnable PRPL Experience Contract</h2>
<p>Every live value above runs from <a href="examples/design_tokens_tui/main.prpl"><code>examples/design_tokens_tui/main.prpl</code></a> (4 Z3 proofs, 0 waivers, 0.43 ms emit).</p>
<pre class="code-block"><code class="language-prpl">{highlighted}</code></pre>
"""
    return body, toc
