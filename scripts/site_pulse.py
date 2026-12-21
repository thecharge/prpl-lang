"""Build the live PRPL-in-WASM PRPL Pulse Monitor & Benchmark Lab page (`site/pulse.html`)."""

from __future__ import annotations

from pathlib import Path
from prpl_highlight import highlight_prpl


def build_pulse_html(root: Path) -> tuple[str, list[tuple[int, str, str]]]:
    src = (root / "examples/pulse/main.prpl").read_text(encoding="utf-8")
    excerpt = "\n".join(src.splitlines()[:70])
    highlighted = highlight_prpl(excerpt)

    toc = [
        (2, "pulse-monitor", "Live Monitor (Honest Provenance)"),
        (2, "pulse-lab", "CPU & GPU Benchmark Lab (Live PRPL WASM)"),
        (2, "pulse-semantics-heading", "Renderer Ladder & ARIA Semantics"),
        (2, "pulse-source", "Runnable PRPL Pulse Source"),
    ]

    body = f"""
<section class="hero" style="padding:0 0 1.25rem">
  <span class="kicker">PRPL Pulse · WASM</span>
  <h1>Monitor &amp; Benchmark Every Target From One PRPL Source</h1>
  <p class="lead">This page runs <code>examples/pulse/main.prpl</code> live inside the compiled Rust PRPL WASM VM. Every metric carries its honest provenance label.</p>
  <div class="hero-actions">
    <a class="btn-primary" href="ide/index.html">Open Pulse in IDE</a>
    <a class="btn-secondary" href="design-system.html">Design System &amp; TUI Lab</a>
    <a class="btn-secondary" href="benchmarks.html">14-Suite Performance Lab</a>
  </div>
</section>

<div id="prpl-pulse-app" class="ds-lab">
  <div class="ds-toolbar" role="toolbar" aria-label="Target platform ladder">
    <button type="button" class="btn-secondary on" data-action="target" data-val="web">T1 Web</button>
    <button type="button" class="btn-secondary" data-action="target" data-val="desktop">T2 Desktop</button>
    <button type="button" class="btn-secondary" data-action="target" data-val="mobile">T3 Mobile</button>
    <button type="button" class="btn-secondary" data-action="target" data-val="terminal">T4 Terminal</button>
    <button type="button" class="btn-secondary" data-action="target" data-val="esp32c3">T5 ESP32-C3</button>
    <button type="button" class="btn-secondary" data-action="target" data-val="ch32v003">T6 CH32V003</button>
  </div>

  <div class="ds-toolbar" role="toolbar" aria-label="Lab workload and controls">
    <button type="button" class="btn-secondary on" data-action="workload" data-val="particles">Particles</button>
    <button type="button" class="btn-secondary" data-action="workload" data-val="image_filter">Image Filter</button>
    <button type="button" class="btn-secondary" data-action="workload" data-val="csv_pipeline">CSV Pipeline</button>
    <label>Size N <input id="pulse-size" type="range" min="200" max="5000" step="200" value="2000"></label>
    <button type="button" class="btn-secondary" data-action="run">Run Lab</button>
    <button type="button" class="btn-secondary" data-action="pause">Pause</button>
    <button type="button" class="btn-secondary" data-action="locale">EN / BG</button>
  </div>

  <div id="pulse-badge" class="ds-swatch" aria-live="polite">Loading compiled PRPL WASM runtime…</div>
  <pre id="pulse-tui-view" class="ds-tui-box" aria-label="Live PRPL Pulse btop-style TrueColor TUI"></pre>

  <h2 id="pulse-monitor">Live Monitor (Honest Provenance)</h2>
  <table>
    <thead><tr><th>Metric</th><th>Value</th><th>Source Label</th></tr></thead>
    <tbody id="pulse-monitor-body"></tbody>
  </table>

  <h2 id="pulse-lab">CPU &amp; GPU Benchmark Lab (Live PRPL WASM)</h2>
  <table>
    <thead><tr><th>Benchmark Field</th><th>Measured Output</th><th>Source Label</th></tr></thead>
    <tbody id="pulse-lab-body"></tbody>
  </table>

  <h2 id="pulse-semantics-heading">Renderer Ladder &amp; ARIA Semantics</h2>
  <pre id="pulse-semantics" class="ds-sem-box"></pre>
</div>

<h2 id="pulse-source">Runnable PRPL Pulse Source</h2>
<p>Full source lives in <a href="examples/pulse/main.prpl"><code>examples/pulse/main.prpl</code></a> (3 Z3 proofs, 157 KB native binary, 0 B post-arena).</p>
<pre class="code-block"><code class="language-prpl">{highlighted}</code></pre>
"""
    return body, toc
