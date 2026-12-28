"""Build the live PRPL-in-WASM Interactive Demos & Playable Animations Studio (`site/demos.html`)."""

from __future__ import annotations

from pathlib import Path

DEMOS = [
    (
        "fireflies_sync",
        "1 · Fireflies Sync",
        "Bioluminescent Kuramoto/Mirollo-Strogatz oscillator swarm synchronizing from chaos into unison.",
        "Coupling",
        "examples/fireflies_sync/main.prpl",
    ),
    (
        "heartbeat_wave",
        "2 · Heartbeat Wave",
        "FitzHugh-Nagumo cardiac excitable-medium wavefronts and spiral propagation.",
        "Excitation",
        "examples/heartbeat_wave/main.prpl",
    ),
    (
        "chaos_attractors",
        "3 · Chaos Attractors",
        "3D Lorenz strange attractor trajectories projected in real time with glowing phase trails.",
        "Rho Drive",
        "examples/chaos_attractors/main.prpl",
    ),
    (
        "mandelbulb",
        "4 · Mandelbulb 3D",
        "Interactive 3D Mandelbulb fractal orbit-trap projection rotating across power harmonics.",
        "Power",
        "examples/mandelbulb/main.prpl",
    ),
    (
        "missing_link_studio",
        "5 · Missing Link Studio",
        "Reactive harmonic waveform and spectral synthesizer bars driven by PRPL math.",
        "Harmonics",
        "examples/missing_link_studio/main.prpl",
    ),
    (
        "x_algorithm",
        "6 · X Algorithm Ranker",
        "22-head candidate scoring waterfall & top-50 diversity ranking (2.4x 1T vs Rust; 2,976 feeds/s at 8T).",
        "Diversity",
        "examples/x_algorithm/main.prpl",
    ),
]


def build_demos_html(_root: Path) -> tuple[str, list[tuple[int, str, str]]]:
    toc = [
        (2, "demos-stage", "Playable PRPL-in-WASM Animations"),
        (2, "demos-catalog", "Featured Demos & Source"),
    ]
    tabs = "\n".join(
        f'      <button type="button" class="btn-secondary{" on" if i == 0 else ""}" '
        f'aria-pressed="{"true" if i == 0 else "false"}" data-demo="{did}">{label}</button>'
        for i, (did, label, _, _, _) in enumerate(DEMOS)
    )
    rows = "\n".join(
        f'    <tr><td><strong>{label}</strong></td><td>{desc}</td>'
        f'<td><a href="ide/index.html#project={did}">Open in Browser IDE</a> · '
        f'<code>{src}</code></td></tr>'
        for did, label, desc, _, src in DEMOS
    )

    body = f"""
<section class="hero" style="padding:0 0 1.25rem">
  <span class="kicker">Interactive Demos · PRPL WASM</span>
  <h1>Playable PRPL Animations &amp; Live Simulations</h1>
  <p class="lead">Every demo executes real PRPL code inside WebAssembly and animates live on canvas with interactive controls.</p>
  <div class="hero-actions">
    <a class="btn-primary" href="ide/index.html#project=fireflies_sync">Open in Browser IDE</a>
    <a class="btn-secondary" href="benchmarks.html">Performance Lab (16 Suites)</a>
    <a class="btn-secondary" href="pulse.html">PRPL Pulse</a>
  </div>
</section>

<div id="prpl-demos-app" class="ds-lab" aria-label="PRPL Interactive Demos Studio">
  <h2 id="demos-stage">Playable PRPL-in-WASM Animations</h2>
  <p id="demo-desc">Bioluminescent Kuramoto/Mirollo-Strogatz oscillator swarm synchronizing from chaos into unison.</p>

  <div class="ds-control-deck">
    <div class="ds-toolbar" role="toolbar" aria-label="Select interactive demo">
{tabs}
    </div>

    <div class="ds-toolbar" role="toolbar" aria-label="Playback and parameter controls">
      <button type="button" id="demo-play" class="btn-primary" aria-pressed="true">Pause [Space]</button>
      <button type="button" id="demo-step" class="btn-secondary">Step [.]</button>
      <button type="button" id="demo-reset" class="btn-secondary">Reset [r]</button>
      <label class="ds-inline-label" for="demo-speed">Speed
        <input id="demo-speed" type="range" min="25" max="300" value="100" step="25">
      </label>
      <label class="ds-inline-label" for="demo-param"><span id="demo-param-name">Coupling</span>
        <input id="demo-param" type="range" min="10" max="100" value="65" step="5">
      </label>
      <a id="demo-ide-link" class="btn-secondary" href="ide/index.html#project=fireflies_sync">Edit PRPL Source ↗</a>
    </div>
  </div>

  <p id="demo-badge" class="ds-swatch" aria-live="polite">Booting PRPL WASM runtime…</p>

  <div class="ds-term-window">
    <div class="ds-term-bar">
      <span class="ds-dot ds-dot-red"></span>
      <span class="ds-dot ds-dot-amber"></span>
      <span class="ds-dot ds-dot-sage"></span>
      <span id="demo-stage-title" class="ds-term-title">PRPL WASM · fireflies_sync · 60 FPS</span>
    </div>
    <canvas id="demo-canvas" width="960" height="460" style="width:100%;height:auto;display:block;background:#070b14;border-radius:0 0 10px 10px"></canvas>
  </div>
</div>

<h2 id="demos-catalog">Featured Demos &amp; Source</h2>
<table>
  <thead><tr><th>Demo</th><th>Simulation</th><th>IDE &amp; Source</th></tr></thead>
  <tbody>
{rows}
  </tbody>
</table>
"""
    return body, toc
