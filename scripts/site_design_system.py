"""Build the live interactive PRPL Design System, Day-0 Kit & TUI Lab page (`site/design-system.html`)."""

from __future__ import annotations

from pathlib import Path
from prpl_highlight import highlight_prpl


def build_design_system_html(root: Path) -> tuple[str, list[tuple[int, str, str]]]:
    example_src = (root / "examples/design_tokens_tui/main.prpl").read_text(encoding="utf-8")
    excerpt = "\n".join(example_src.splitlines()[:78])
    highlighted = highlight_prpl(excerpt)

    toc = [
        (2, "live-multi-target-lab", "Live Multi-Target TUI, Web, Desktop & MCU Lab"),
        (2, "spring-physics-playground", "Spring Physics & Reduced-Motion Math Lab"),
        (2, "color-wcag-rgb565", "Porter-Duff Alpha, WCAG 2.2 & RGB565 Parity"),
        (2, "prpl-source-contract", "Runnable PRPL Experience Contract Source"),
    ]

    body = f"""
<section class="hero" style="padding:0 0 1.25rem">
  <span class="kicker">Day-0 Kit · DTCG 2025.10</span>
  <h1>One Typed Contract for TUI, Web, Desktop, Mobile &amp; Embedded</h1>
  <p class="lead">Author colors, springs, state machines, and semantics once in PRPL. Check WCAG 2.2 contrast, RGB565 quantization, flash safety, and keyboard reachability at compile time.</p>
  <div class="hero-actions">
    <a class="btn-primary" href="ide/index.html">Open in Browser IDE</a>
    <a class="btn-secondary" href="guides/design-system-and-tui.html">Read TUI &amp; Day-0 Guide</a>
    <a class="btn-secondary" href="benchmarks.html">13-Suite Performance Lab</a>
  </div>
</section>

<div id="prpl-design-lab" class="ds-lab">
  <h2 id="live-multi-target-lab">Live Multi-Target TUI, Web, Desktop &amp; MCU Lab</h2>
  <p>Drive the Smart Climate Controller with one typed state machine across five target renderers. Switch between English and Bulgarian Cyrillic live.</p>

  <div class="ds-toolbar" role="toolbar" aria-label="Target and environment controls">
    <button type="button" class="btn-secondary on" data-action="target" data-val="tui">TUI Terminal</button>
    <button type="button" class="btn-secondary" data-action="target" data-val="web">Web CSS</button>
    <button type="button" class="btn-secondary" data-action="target" data-val="desktop">Desktop Slint</button>
    <button type="button" class="btn-secondary" data-action="target" data-val="lvgl">Embedded LVGL</button>
    <button type="button" class="btn-secondary" data-action="target" data-val="micro">CH32V003 1-bit</button>
  </div>

  <div class="ds-toolbar" role="toolbar" aria-label="Screen and environmental axes">
    <button type="button" class="btn-secondary on" data-action="screen" data-val="control">1. Control</button>
    <button type="button" class="btn-secondary" data-action="screen" data-val="settings">2. Settings</button>
    <button type="button" class="btn-secondary" data-action="screen" data-val="reset">3. Reset Dialog</button>
    <button type="button" class="btn-secondary" data-action="theme">Toggle Theme</button>
    <button type="button" class="btn-secondary" data-action="contrast">Toggle Contrast</button>
    <button type="button" class="btn-secondary" data-action="motion">Cycle Motion</button>
    <button type="button" class="btn-secondary" data-action="locale">EN / BG</button>
  </div>

  <div class="ds-toolbar" role="toolbar" aria-label="Climate intents">
    <button type="button" class="btn-secondary" data-action="temp-dn">− 1 °C</button>
    <button type="button" class="btn-secondary" data-action="temp-up">+ 1 °C</button>
    <button type="button" class="btn-secondary" data-action="eco">Toggle Eco</button>
    <button type="button" class="btn-secondary" data-action="mode">Cycle Mode</button>
    <button type="button" class="btn-secondary" data-action="confirm-reset">Confirm Reset</button>
  </div>

  <div class="ds-split">
    <div id="ds-target-preview" aria-live="polite"></div>
    <pre id="ds-semantics-out" class="ds-sem-box" aria-label="Generated ARIA and AccessKit semantics tree"></pre>
  </div>

  <h2 id="spring-physics-playground">Spring Physics &amp; Reduced-Motion Math Lab</h2>
  <p>Explore the closed-form damped harmonic oscillator behind PRPL springs. Lowering emits CSS <code>linear()</code> for Web and Q2.14 fixed-point flash tables for MCUs.</p>
  <div class="ds-toolbar">
    <button type="button" class="btn-secondary" data-action="preset-spring" data-val="default">Standard (k=700, ζ=0.9)</button>
    <button type="button" class="btn-secondary" data-action="preset-spring" data-val="expressive">Expressive (k=800, ζ=0.6)</button>
    <label>Stiffness k <input id="ds-k" type="range" min="100" max="1200" step="20" value="700"></label>
    <label>Damping ζ <input id="ds-zeta" type="range" min="0.3" max="1.2" step="0.05" value="0.9"></label>
  </div>
  <svg id="ds-spring-svg" viewBox="0 0 430 156" role="img" aria-label="Damped spring response curve" style="width:100%;max-width:560px;height:auto;display:block;margin:0.75rem 0"></svg>
  <p id="ds-spring-stats" class="muted"></p>
  <pre id="ds-spring-lut" class="ds-sem-box"></pre>

  <h2 id="color-wcag-rgb565">Porter-Duff Alpha, WCAG 2.2 &amp; RGB565 Parity</h2>
  <p>Adjust scrim alpha to check Porter-Duff compositing and WCAG 2.2 contrast ratios. Confirm identical RGB565 output across GPU WGSL and CPU fallback.</p>
  <div class="ds-toolbar">
    <label>Accent Alpha α <input id="ds-alpha" type="range" min="0.2" max="1.0" step="0.05" value="0.75"></label>
  </div>
  <div id="ds-contrast-swatch" class="ds-swatch"></div>
  <p id="ds-contrast-out" class="muted"></p>
</div>

<h2 id="prpl-source-contract">Runnable PRPL Experience Contract Source</h2>
<p>Every value above comes from <a href="examples/design_tokens_tui/main.prpl"><code>examples/design_tokens_tui/main.prpl</code></a> (4 Z3 proofs, 0 waivers, 0.45 ms multi-target emit).</p>
<pre class="code-block"><code class="language-prpl">{highlighted}</code></pre>
"""
    return body, toc
