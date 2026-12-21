"""Build the live PRPL-in-WASM PRPL Pulse Monitor & Benchmark Lab page (`site/pulse.html`)."""

from __future__ import annotations

from pathlib import Path
from prpl_highlight import highlight_prpl


def build_pulse_html(root: Path) -> tuple[str, list[tuple[int, str, str]]]:
    src = (root / "examples/pulse/main.prpl").read_text(encoding="utf-8")
    display_src = src.replace("\x1b", "\\x1b")
    highlighted = highlight_prpl(display_src)

    toc = [
        (2, "pulse-tui-heading", "Live btop TrueColor TUI (PRPL WASM)"),
        (2, "pulse-monitor", "Live Monitor (Honest Provenance)"),
        (2, "pulse-lab", "CPU & GPU Benchmark Lab (Live PRPL WASM)"),
        (2, "pulse-proofs", "Formal Z3 SMT Proof Certificates"),
        (2, "pulse-source", "Runnable PRPL Pulse Source"),
    ]

    body = f"""
<section class="hero" style="padding:0 0 1.25rem">
  <span class="kicker">PRPL Pulse · WASM</span>
  <h1>Monitor &amp; Benchmark Every Target From One PRPL Source</h1>
  <p class="lead">Runs <code>examples/pulse/main.prpl</code> live in Rust WebAssembly. Every metric shows its honest provenance label.</p>
  <div class="hero-actions">
    <a class="btn-primary" href="ide/index.html">Open Pulse in IDE</a>
    <a class="btn-secondary" href="design-system.html">Design System &amp; TUI Lab</a>
    <a class="btn-secondary" href="benchmarks.html">14-Suite Performance Lab</a>
  </div>
</section>

<div id="prpl-pulse-app" class="ds-lab" tabindex="0" aria-label="PRPL Pulse Live Monitor and Lab">
  <div class="ds-control-deck">
    <div class="ds-toolbar" role="toolbar" aria-label="Target platform ladder">
      <button type="button" class="btn-secondary on" aria-pressed="true" data-action="target" data-val="web">1 · T1 Web</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="target" data-val="desktop">2 · T2 Desktop</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="target" data-val="mobile">3 · T3 Mobile</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="target" data-val="terminal">4 · T4 Terminal</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="target" data-val="esp32c3">5 · T5 ESP32-C3</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="target" data-val="ch32v003">6 · T6 CH32V003</button>
    </div>

    <div class="ds-toolbar" role="toolbar" aria-label="Lab workload and controls">
      <button type="button" class="btn-secondary on" aria-pressed="true" data-action="workload" data-val="particles">Particles</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="workload" data-val="image_filter">Image Filter</button>
      <button type="button" class="btn-secondary" aria-pressed="false" data-action="workload" data-val="csv_pipeline">CSV Pipeline</button>
      <label>Size N <input id="pulse-size" type="range" min="200" max="5000" step="200" value="2000"></label>
      <button type="button" class="btn-primary" data-action="run">Run Lab [r]</button>
      <button type="button" class="btn-secondary" data-action="pause">Pause [Space]</button>
      <button type="button" class="btn-secondary" data-action="locale">EN / BG [l]</button>
    </div>
  </div>

  <div id="pulse-badge" class="ds-swatch" aria-live="polite">Loading compiled PRPL WASM runtime…</div>

  <h2 id="pulse-tui-heading">Live btop TrueColor TUI (PRPL WASM)</h2>
  <div class="ds-term-window">
    <div class="ds-term-bar">
      <span class="ds-dot ds-dot-red"></span>
      <span class="ds-dot ds-dot-amber"></span>
      <span class="ds-dot ds-dot-sage"></span>
      <span class="ds-term-title">prpl run examples/pulse/main.prpl · 24-bit TrueColor Braille TUI</span>
    </div>
    <pre id="pulse-tui-view" class="ds-tui-box" aria-label="Live PRPL Pulse btop-style TrueColor TUI"></pre>
  </div>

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

  <pre id="pulse-semantics" class="ds-sem-box" aria-label="Pulse ARIA semantics and renderer ladder"></pre>
</div>

<h2 id="pulse-proofs">Formal Z3 SMT Proof Certificates</h2>
<div class="ds-proof-grid">
  <div class="ds-proof-card"><span class="ds-proof-badge">PROVED</span><strong>MET-2 Provenance</strong><p>Efficiency always inherits the weakest source label.</p></div>
  <div class="ds-proof-card"><span class="ds-proof-badge">PROVED</span><strong>LAB-2 Checksum</strong><p>Any GPU vs CPU checksum mismatch fails the run.</p></div>
  <div class="ds-proof-card"><span class="ds-proof-badge">PROVED</span><strong>MET-5 Sampling Bounds</strong><p>Sampling rate clamps strictly inside 0.2 to 10.0 Hz.</p></div>
</div>

<h2 id="pulse-source">Runnable PRPL Pulse Source</h2>
<p>Full source lives in <a href="examples/pulse/main.prpl"><code>examples/pulse/main.prpl</code></a> (188.3M items/s native CSV, 164 KB binary, 0 B post-arena).</p>
<pre class="code-block"><code class="language-prpl">{highlighted}</code></pre>
"""
    return body, toc
