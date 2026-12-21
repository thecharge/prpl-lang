"""Build the live PRPL-in-WASM OpenTUI + Rune Adapter Studio (`site/opentui-rune.html`)."""

from __future__ import annotations

from pathlib import Path
from prpl_highlight import highlight_prpl


def build_opentui_rune_html(root: Path) -> tuple[str, list[tuple[int, str, str]]]:
    src = (root / "examples/opentui_rune_adapter/main.prpl").read_text(encoding="utf-8")
    display_src = src.replace("\x1b", "\\x1b")
    highlighted = highlight_prpl(display_src)

    toc = [
        (2, "otui-live-stage", "Live OpenTUI + Rune Terminal (PRPL WASM)"),
        (2, "otui-parity", "1:1 Feature Parity Matrix"),
        (2, "otui-proofs", "Formal Z3 SMT Proofs"),
        (2, "otui-source", "Pure-PRPL Adapter Source"),
    ]

    body = f"""
<section class="hero" style="padding:0 0 1.25rem">
  <span class="kicker">OpenTUI + Rune · WASM</span>
  <h1>1:1 OpenTUI &amp; Rune Interactivity in PRPL</h1>
  <p class="lead">Recreates Yoga flexbox, dirty-cell diffing, 10K virtual rows, rune-edit undo, and agent clocks without touching core.</p>
  <div class="hero-actions">
    <a class="btn-primary" href="ide/index.html">Open in Browser IDE</a>
    <a class="btn-secondary" href="design-system.html">Design System Studio</a>
    <a class="btn-secondary" href="benchmarks.html">Performance Lab</a>
  </div>
</section>

<div id="prpl-otui-app" class="ds-lab" aria-label="OpenTUI and Rune PRPL Adapter Studio">
  <h2 id="otui-live-stage">Live OpenTUI + Rune Terminal (PRPL WASM)</h2>
  <p>Use buttons, keyboard shortcuts, or click directly on the terminal tabs. Every frame runs live in PRPL inside WebAssembly.</p>

  <div class="ds-control-deck">
    <div class="ds-toolbar" role="toolbar" aria-label="OpenTUI TabSelect">
      <button type="button" class="btn-secondary on" aria-pressed="true" data-ev="tab_0">1 · Workspace</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-ev="tab_1">2 · Code &amp; Diff</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-ev="tab_2">3 · FrameBuffer</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-ev="tab_3">4 · Rune Knobs</button>
    </div>

    <div class="ds-toolbar" role="toolbar" aria-label="Rune interactivity and agent controls">
      <button type="button" class="btn-secondary" data-ev="up">↑ Row</button>
      <button type="button" class="btn-secondary" data-ev="down">↓ Row</button>
      <button type="button" class="btn-secondary" data-ev="page_down">PgDn (+100 rows)</button>
      <button type="button" class="btn-secondary" data-ev="slider_dn">Slider −</button>
      <button type="button" class="btn-secondary" data-ev="slider_up">Slider +</button>
      <button type="button" class="btn-primary" data-ev="clock_50ms">Step Clock +50ms [c]</button>
    </div>

    <div class="ds-toolbar" role="toolbar" aria-label="Editor, theme, filter, and resize">
      <button type="button" class="btn-secondary" data-ev="type_char">Type Edit</button>
      <button type="button" class="btn-secondary" data-ev="undo">Undo [u]</button>
      <button type="button" class="btn-secondary" data-ev="theme">DEC 2031 Theme [t]</button>
      <button type="button" class="btn-secondary" data-ev="filter">Post Filter [f]</button>
      <button type="button" class="btn-secondary" data-ev="resize_80">80×24</button>
      <button type="button" class="btn-secondary" data-ev="resize_120">120×34</button>
    </div>
  </div>

  <p id="otui-badge" class="ds-swatch" aria-live="polite">Loading PRPL WASM runtime…</p>

  <div class="ds-split">
    <div class="ds-term-window">
      <div class="ds-term-bar">
        <span class="ds-dot ds-dot-red"></span>
        <span class="ds-dot ds-dot-amber"></span>
        <span class="ds-dot ds-dot-sage"></span>
        <span id="otui-term-title" class="ds-term-title">prpl run examples/opentui_rune_adapter/main.prpl · WASM</span>
      </div>
      <pre id="otui-tui-view" class="ds-tui" aria-live="polite"></pre>
    </div>
    <pre id="otui-inspector" class="ds-sem-box" aria-label="Yoga layout rects, dirty-cell diff, and AccessKit semantics"></pre>
  </div>
</div>

<h2 id="otui-parity">1:1 Feature Parity Matrix</h2>
<table>
  <thead><tr><th>Capability</th><th>OpenTUI / Rune Reference</th><th>Pure-PRPL Adapter</th></tr></thead>
  <tbody>
    <tr><td>Flexbox Layout</td><td>Yoga / Taffy LayoutStore</td><td><code>compute_flexbox_layout</code> (9 nodes + resize reflow)</td></tr>
    <tr><td>Dirty-Cell Diff</td><td>CliRenderer retained scene</td><td><code>diff_frame_lines</code> (73%+ cells skipped)</td></tr>
    <tr><td>Virtual Scrolling</td><td>Rune <code>virtual_rows</code></td><td>O(viewport_h) window over 10,000 rows</td></tr>
    <tr><td>Rich Text + Undo</td><td><code>rune-edit</code> caret &amp; undo</td><td>Typed undo stack + inline pill tokens</td></tr>
    <tr><td>Hit-Testing</td><td>Click-to-focus rect query</td><td><code>hit_test_layout(rects, x, y)</code></td></tr>
    <tr><td>Agent Control</td><td>Headless clock + tree dump</td><td><code>step_clock(50ms)</code> + JSON rects + AccessKit</td></tr>
  </tbody>
</table>

<h2 id="otui-proofs">Formal Z3 SMT Proofs</h2>
<div class="ds-proof-grid">
  <div class="ds-proof-card"><span class="ds-proof-badge">PROVED</span><strong>Yoga/Taffy Bounds</strong><p>Padded child boxes never overflow their parent container.</p></div>
  <div class="ds-proof-card"><span class="ds-proof-badge">PROVED</span><strong>Dirty-Cell Bound</strong><p>Dirty cell counts never exceed total screen cells.</p></div>
  <div class="ds-proof-card"><span class="ds-proof-badge">PROVED</span><strong>Virtual Row Window</strong><p>Windowed slice never indexes past the 10K list end.</p></div>
  <div class="ds-proof-card"><span class="ds-proof-badge">PROVED</span><strong>Hit-Test Exactness</strong><p>Matched coordinates always lie inside the widget rect.</p></div>
</div>

<h2 id="otui-source">Pure-PRPL Adapter Source</h2>
<p>Full adapter package: <a href="examples/opentui_rune_adapter/main.prpl"><code>examples/opentui_rune_adapter/main.prpl</code></a> (0 core changes, 4 Z3 proofs).</p>
<pre class="code-block"><code class="language-prpl">{highlighted}</code></pre>
"""
    return body, toc
