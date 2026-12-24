"""Build the interactive climate controller and source inspector."""

from __future__ import annotations

from pathlib import Path
from prpl_highlight import highlight_prpl


def build_design_system_html(root: Path) -> tuple[str, list[tuple[int, str, str]]]:
    example_src = (root / "examples/design_tokens_tui/main.prpl").read_text(encoding="utf-8")
    display_src = example_src.replace("\x1b", "\\x1b")
    highlighted = highlight_prpl(display_src)

    toc = [
        (2, "Climate controls", "live-multi-target-lab"),
        (2, "Source previews", "bindings"),
        (2, "Motion samples", "spring-physics-playground"),
        (2, "Color and contrast", "color-wcag-rgb565"),
        (2, "What Z3 checks", "z3-proof-certificates"),
        (2, "PRPL source", "prpl-source-contract"),
    ]
    body = f"""
<header>
  <span class="kicker">Design system · PRPL in WebAssembly</span>
  <h1>One thermostat, two views</h1>
  <p class="lead">Change the temperature and watch the terminal follow. Both views use the same PRPL function to update the thermostat.</p>
  <div class="ds-toolbar">
    <a class="ds-link" href="guides/design-system-and-tui.html">Follow the code</a>
    <a class="ds-link" href="event-horizon.html">Explore another terminal example</a>
  </div>
</header>

<div id="prpl-design-lab" class="ds-lab" aria-busy="true">
  <h2 id="live-multi-target-lab">Climate controls</h2>
  <progress id="ds-loading" aria-label="Loading PRPL"></progress>
  <div class="ds-flex">
    <button class="ds-control" data-action="theme" aria-pressed="false">Light theme</button>
    <span class="ds-help"><button class="ds-control" data-action="contrast" aria-describedby="ds-tip" aria-pressed="false">More contrast</button>
      <span role="tooltip" id="ds-tip" hidden>Use pure white or black text in the preview.</span></span>
    <button class="ds-control" data-action="locale" aria-pressed="false" lang="bg">Български</button>
    <label>Motion <select id="ds-motion"><option value="full">Full</option><option value="reduced">Reduced</option><option value="none">Off</option></select></label>
  </div>
  <div class="ds-grid">
    <section class="ds-surface ds-stack" id="ds-web" data-ds-theme="dark" aria-label="Thermostat">
      <div role="tablist" aria-label="Controller" class="ds-flex">
        <button id="ds-control" class="ds-control" role="tab" data-key="control" aria-controls="ds-temperature" aria-selected="true">Control</button>
        <button id="ds-settings" class="ds-control" role="tab" data-key="settings" aria-controls="ds-options" aria-selected="false" tabindex="-1">Settings</button>
      </div>
      <div id="ds-temperature" class="ds-stack" role="tabpanel" aria-labelledby="ds-control">
        <label id="ds-temperature-name" for="ds-temp">Target temperature</label>
        <output for="ds-temp" id="ds-reading">21 °C</output>
        <input type="range" min="16" max="30" value="21" step="1" id="ds-temp">
        <div class="ds-flex">
          <button class="ds-control" data-key="-">− 1 °C</button>
          <button class="ds-control" data-key="+">+ 1 °C</button>
        </div>
      </div>
      <div id="ds-options" class="ds-stack" role="tabpanel" aria-labelledby="ds-settings" hidden>
        <label><input id="ds-eco" type="checkbox" role="switch"> <span id="ds-eco-name">Eco mode</span></label>
        <fieldset class="ds-flex"><legend id="ds-mode-name">Mode</legend>
          <label><input name="climate" type="radio" value="auto" checked> <span id="ds-auto">Auto</span></label>
          <label><input name="climate" type="radio" value="heat"> <span id="ds-heat">Heat</span></label>
          <label><input name="climate" type="radio" value="cool"> <span id="ds-cool">Cool</span></label>
        </fieldset>
        <form id="ds-set" novalidate class="ds-stack">
          <label for="ds-number" id="ds-number-name">Set a target from 16 to 30 °C</label>
          <div class="ds-flex">
            <input id="ds-number" required type="number" step="1" min="16" max="30" aria-describedby="ds-error">
            <button type="submit" class="ds-control" id="ds-save">Apply</button>
          </div>
          <span id="ds-error" role="alert"></span>
        </form>
      </div>
      <div class="ds-flex">
        <button class="ds-control" data-key="reset" id="ds-reset" aria-haspopup="dialog">Reset…</button>
        <span id="ds-status" role="status"></span>
      </div>
      <dialog id="ds-dialog" role="alertdialog" aria-labelledby="ds-prompt" aria-describedby="ds-warning" class="ds-surface">
        <strong id="ds-prompt">Reset thermostat?</strong>
        <p id="ds-warning">Restore 21 °C, auto mode and Eco off.</p>
        <div class="ds-flex">
          <button class="ds-control" data-key="cancel" autofocus>Cancel</button>
          <button class="ds-control" data-key="confirm">Confirm reset</button>
        </div>
      </dialog>
    </section>
    <section class="ds-term-window" aria-label="Terminal">
      <div class="ds-term-bar">Terminal · ANSI</div>
      <pre class="ds-tui-box" id="ds-target-preview" tabindex="0">Loading PRPL…</pre>
      <div class="ds-term-bar" id="ds-term-title" role="status">Starting the VM</div>
    </section>
  </div>
  <details>
    <summary>Keyboard shortcuts and current state</summary>
    <p>Use + and − for temperature, E for Eco, M for mode, T for theme, C for contrast and L for language. Press Escape to cancel a reset.</p>
    <pre id="ds-semantics-out" class="ds-sem-box" tabindex="0"></pre>
  </details>

  <h2 id="bindings">Source previews</h2>
  <p>These snippets update with the thermostat. This page runs only the browser controls and terminal view.</p>
  <div class="ds-flex">
    <label>Target <select id="ds-source">
      <option value="web">Web CSS</option><option value="desktop">Desktop · Slint</option>
      <option value="swift">Mobile · SwiftUI</option><option value="compose">Mobile · Compose</option>
      <option value="lvgl">MCU · LVGL</option><option value="micro">MCU · CH32V003</option>
    </select></label>
    <label><input type="checkbox" id="ds-wrap" checked> Wrap lines</label>
  </div>
  <div class="ds-flex">
    <span class="ds-help">
      <button id="ds-jump" class="ds-control" aria-haspopup="menu" aria-controls="ds-menu" aria-expanded="false">Go to…</button>
      <div id="ds-menu" role="menu" class="ds-stack" aria-labelledby="ds-jump" hidden>
        <a role="menuitem" tabindex="-1" href="#spring-physics-playground">Motion</a>
        <a role="menuitem" tabindex="-1" href="#color-wcag-rgb565">Palette</a>
        <a role="menuitem" tabindex="-1" href="#prpl-source-contract">PRPL program</a>
      </div>
    </span>
  </div>
  <pre id="ds-binding" class="ds-sem-box" aria-label="Generated source" tabindex="0"></pre>

  <h2 id="spring-physics-playground">Motion samples</h2>
  <p>Compare 21 samples of a spring starting at rest. Reduced motion fades in place. Off shows the final state immediately.</p>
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

  <h2 id="color-wcag-rgb565">Color and contrast</h2>
  <p>Change the opacity of the accent over the background. The CPU packs the result into 16 bits for small displays.</p>
  <div class="ds-toolbar">
    <label>Accent Alpha α <input id="ds-alpha" type="range" min="0.2" max="1.0" step="0.05" value="0.75"></label>
  </div>
  <fieldset class="ds-flex"><legend>Visible colors</legend>
    <label><input id="ds-all" type="checkbox" checked> All</label>
    <label><input name="role" type="checkbox" checked value="surface"> Surface</label>
    <label><input name="role" type="checkbox" checked value="text"> Text</label>
    <label><input name="role" type="checkbox" checked value="accent"> Accent</label>
    <label><input name="role" type="checkbox" checked value="ok"> Status</label>
  </fieldset>
  <div id="ds-palette-strip" class="ds-palette-strip" aria-label="Active sndv.xyz color tokens"></div>
  <div id="ds-contrast-swatch" class="ds-swatch" aria-live="polite"></div>
  <p id="ds-contrast-out" class="muted"></p>
  <div class="ds-scroll" tabindex="0" role="region" aria-label="Palette values">
    <table><caption>Selected colors on the display</caption>
      <thead><tr><th scope="col">Role</th><th scope="col">sRGB</th><th scope="col">RGB565</th></tr></thead>
      <tbody id="ds-colors"></tbody>
    </table>
  </div>
</div>

<h2 id="z3-proof-certificates">What Z3 checks</h2>
<p>For every 8-bit RGB input, the packed value fits in 16 bits and preserves each quantized channel. The temperature proof covers integer inputs from −50 to 120 °C.</p>
<p>Run <code>prpl prove examples/design_tokens_tui/main.prpl</code> locally to check both properties.</p>
<h2 id="prpl-source-contract">PRPL source</h2>
<p><a href="examples/design_tokens_tui/main.prpl">Open the program</a> and follow <code>action</code> into <code>climate_step</code>.</p>
<pre class="code-block"><code class="language-prpl">{highlighted}</code></pre>
"""
    return body, toc
