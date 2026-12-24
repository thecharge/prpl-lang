"""Static shells for PRPL experiments. The worker runs the displayed source."""

from html import escape
from pathlib import Path
import shutil

from site_explore import life_poster
from site_layout import page_shell
from site_sources import ROOT

HOME = f"""<section class="lab-feature">
  <a href="hopf-loom.html" class="feature-loom">
    <img src="assets/loom.webp" alt="" width="800" height="533">
    <div><small>01 / Geometry · Live WASM</small><h2>Hopf Loom ↗</h2>
    <p>Turn 48 circles into a sculpture with 1,128 links. Pull them apart and watch the count change.</p></div>
  </a>
  <a href="yesterday.html">{life_poster()}<div><small>02 / Conway’s Life · Live WASM</small>
    <h2>Yesterday ↗</h2><p>Draw a future. Search 2⁶⁰ possible pasts and replay the closest match.</p></div></a>
  <a href="bloody-good.html"><img src="assets/bloody-good.webp" alt="" width="800" height="450">
    <div><small>03 / Reverse motion · Live WASM</small>
    <h2>Bloody Good ↗</h2><p>Send 616 drops of blood back through time to form the PRPL wordmark.</p></div></a>
  <a href="event-horizon.html"><img src="assets/event-horizon.webp" alt="" width="800" height="452">
    <div><small>04 / Design system · Live WASM</small>
    <h2>Event Horizon ↗</h2><p>Steer a black hole in a terminal built from twelve characters.</p></div></a>
  <a href="echo-vault.html" class="vault-feature">
    <img src="assets/echo-vault.webp" alt="" width="800" height="450">
    <div><small>05 / Play · PRPL → WASM</small><h2>Echo Vault ↗</h2>
    <p>Fight seven sentries in a raycast arena. Rewind five seconds and change the outcome.</p></div></a>
</section>
"""

LOOM = """
<div class="lab-title"><div><small>01 / Computational geometry</small><h1>Hopf Loom</h1></div>
<a href="yesterday.html">Next · Yesterday →</a></div>
<p class="lab-deck">Every circle passes through every other circle. Pull the weave apart to break the links.</p>
<div class="lab-box">
  <div class="loom-stage">
    <canvas id="sculpture" width="900" height="620" tabindex="0" aria-label="Rotating linked rings. Drag or use arrow keys to turn."></canvas>
    <div class="stage-tag">PRPL / 3D <span id="render-mode"></span></div>
    <div class="loom-meter"><span>FPS <b id="fps">…</b></span><span>Mesh <b id="mesh-size">…</b></span>
      <span>PRPL peak <b id="vm-peak">…</b></span></div>
    <div class="stage-tools">
      <button id="motion">Pause</button><button id="invert" aria-pressed="false">4D orbit</button>
      <button id="reset-view">Reset view</button>
      <button id="isolate" aria-pressed="false">Isolate two</button>
    </div>
  </div>
  <div class="lab-controls">
    <small>Centerline links</small>
    <strong id="links">—</strong><span id="pairs">Computing geometry…</span>
    <div class="lab-presets">
      <button data-loom="48,5,80,0">Bloom</button><button data-loom="72,9,95,0">Nova</button>
      <button data-loom="36,1,0,0">Torus</button><button data-loom="48,5,80,500">Split</button>
    </div>
    <label>Rings <output>48</output><input id="rings" type="range" min="2" max="80" value="48"></label>
    <label>Waves <output>5</output><input id="waves" type="range" min="1" max="12" value="5"></label>
    <label>Depth <output>80</output><input id="depth" type="range" min="0" max="100" value="80"></label>
    <label>Separation <output>0</output><input id="split" type="range" min="0" max="500" step="5" value="0"></label>
    <button class="hot" id="cad" disabled>SolidCraft script ↓ JSON</button>
    <button id="stl" disabled>Download mesh ↓ STL</button>
  </div>
</div>
"""

LIFE = """
<div class="lab-title"><div><small>02 / Conway’s Game of Life</small><h1>Yesterday</h1></div>
<a href="bloody-good.html">Next · Bloody Good →</a></div>
<p class="lab-deck">Draw the next generation. Could any of the 2⁶⁰ starting boards produce it in one tick?</p>
<div class="lab-box life-box">
  <div class="life-main">
    <div class="life-head"><small>Target / toggle cells</small>
      <div><button id="logo">PRPL</button> <button id="blink">Blinker</button> <button id="clear">Clear</button></div>
    </div>
    <div id="pixels" class="life-grid" role="group" aria-label="Target cells"></div>
    <div class="life-head"><button class="hot" id="solve">Find the past</button><strong id="verdict"></strong></div>
  </div>
  <div class="lab-controls life-counts">
    <small>Minimum edits</small><strong id="edits">—</strong>
    <small>Closest histories</small><strong id="ways">—</strong>
    <small>Fixed cells</small><strong id="fixed">—</strong>
  </div>
  <div class="life-results">
    <div><small>01 / One possible past</small><div class="life-grid" id="seed"></div></div>
    <div><small>02 / One tick later</small><div class="life-grid" id="image"></div></div>
    <div><small>03 / Shared past</small><div class="life-grid" id="shared"></div></div>
  </div>
  <div class="life-actions"><span>Gold marks live cells. Coral marks edits. A ? marks a cell that varies.</span>
  <button id="reverse" disabled>Reverse the replay ↺</button></div>
</div>
"""

FILM = """
<div class="lab-film">
  <video controls playsinline loop muted preload="none" poster="assets/loom.webp" aria-label="Blender orbit around PRPL rings" src="assets/loom.mp4"></video>
  <div><small>Native C11 / Blender / FFmpeg</small><h2>Same program, different lens</h2>
  <p>Play the six-second film. Blender sweeps metal tubes along 192 sets of paths from the native PRPL binary.</p>
  <p>The live view above runs PRPL in a WebAssembly worker. Drag to orbit. Use the arrow keys to turn.</p></div>
</div>
<h2>How can every pair link?</h2>
<p>FPS counts scene draws over the last sample interval. Mesh counts the current vertex and index arrays.
PRPL peak shows the VM’s highest tracked allocation during geometry generation. These exclude browser and GPU overhead.</p>
<p>Imagine circles on a sphere in four dimensions. A stereographic projection brings them into three dimensions.
PRPL builds each projected circle from two perpendicular axes and samples 128 points around it.</p>
<p>PRPL intersects each ring with the plane of another. Exactly one intersection inside the disk signals a link.
Near contact or tangency, the program reports uncertainty. Separation moves alternate rings through each other.</p>
<p>Choose <b>4D orbit</b> to rotate the view through the fourth dimension.
The WebGL camera projects the rings through infinity and back. The links survive the journey.</p>
<p>Counts describe all centerlines. Thick display tubes can overlap.
The STL exports the selected tubes in model units before camera transforms, without manufacturing clearances.</p>
<h2>From circles to solid bodies</h2>
<p>Download the original Bloom model as an <a href="assets/bloom.solidcraft" download>editable SolidCraft document</a>
or a <a href="assets/bloom.step" download>STEP assembly</a>. Each ring is a separate body.</p>
<p>For your current settings, download the SolidCraft script. PRPL generates the full set of rings at 20 mm per model unit.
The shared <code>wire</code> parameter sets their radius. Check clearances before fabrication.</p>
<pre><code>solidcraft-cli run hopf-loom.json --save loom.solidcraft --out loom.step</code></pre>
"""

LIFE_NOTE = """
<h2>Try reversing the replay</h2>
<p>Start with the PRPL logo. Four pixels prevent a perfect match. Send the actual replay back through the solver.
All 60 cells of its past become certain.</p>
<p>Each live cell survives with two or three live neighbors. Three neighbors bring a dead cell to life.
Cells outside the frame stay dead.</p>
<p>Only the last two columns can change the next output column.
PRPL keeps 256 pairs, counts tied histories and reconstructs a sparse winner.
It checks that winner using a separate neighbor counter.</p>
"""


BLOOD = """
<div class="lab-title"><div><small>03 / Reverse motion</small><h1>Bloody Good</h1></div>
<a href="event-horizon.html">Next · Event Horizon →</a></div>
<p class="lab-deck">Run gravity backwards. Watch the last drop find its place.</p>
<div class="blood-box">
  <div class="blood-stage">
    <canvas id="blood" width="1440" height="810" aria-label="Red droplets rise from pools and merge into PRPL"></canvas>
    <div id="caption"></div>
  </div>
  <div class="blood-toolbar">
    <button id="play" class="hot" disabled>Play</button>
    <input type="range" min="0" max="1000" value="0" id="time" aria-label="Reverse playback position" disabled>
    <output id="position">0%</output>
    <button id="splash">New splash</button>
    <span id="drops"></span><span id="blood-mode"></span>
  </div>
</div>
"""

BLOOD_NOTE = """
<p><a href="assets/bloody-good.mp4" download>Download the seven-second film ↓ MP4</a>
 · 1440 × 810 · 30 FPS · seed 42</p>
<h2>Where does a drop land?</h2>
<p>PRPL reads each letter from nine rows of bits. Each lit square releases four drops.
The seed sets their velocities, sizes and release times. PRPL solves for first impact, then samples
the flight, bounce and slide 16 times a second. Drag the playhead to inspect the collision in either direction.</p>
<p>The browser interpolates the samples in reverse. WebGPU lights the merged surface in two passes. A software renderer takes over when WebGPU is unavailable.
Change the gravity in <code>scene</code> and run the source to see how the splash changes.</p>
"""

HORIZON = """
<div class="lab-title"><div><small>04 / Design system TUI</small><h1>Event Horizon</h1></div>
<a href="echo-vault.html">Next · Echo Vault →</a></div>
<p class="lab-deck">A black hole drawn with twelve characters. Tilt the disk to see its far side curve over the shadow.</p>
<div class="terminal" id="terminal" tabindex="0" role="group" aria-label="Interactive terminal. Focus for keyboard shortcuts.">
  <div class="term-line"><b>PRPL / ORBITAL</b><span id="scope">ACQUIRING…</span><span id="cycle"></span></div>
  <canvas id="horizon" width="1452" height="820" aria-label="Animated character map of the disk, bright ring and stars"></canvas>
  <div class="term-line"><span id="signal"></span><span id="palette"></span></div>
  <div id="keys">
    <button data-key="1">[1] Edge</button><button data-key="2">[2] Orbit</button><button data-key="3">[3] Wide</button>
    <button data-key="r">[R] Reverse</button><button data-key="t">[T] Theme</button>
    <button data-key="c">[C] Contrast</button><button data-key="p">[P] Pause</button>
    <button data-key="s" disabled>[S] Save ANSI</button>
  </div>
</div>
"""

HORIZON_NOTE = """
<h2>One frame, two PRPL programs</h2>
<p>From the repository root, run the interactive terminal with Node and PRPL. Use Q to quit.</p>
<pre><code>node examples/event_horizon/terminal.mjs</code></pre>
<p>Focus the terminal to use its shortcuts. Switch between three inclinations, reverse time, or pause and step
with the arrow keys. Save the current frame as a truecolor ANSI file for a terminal at least 121 columns wide.</p>
<p>Event Horizon computes the sky, curved disk and 32 phases of each brightness curve.
This is a stylized lens effect. Run <code>prpl run examples/event_horizon/main.prpl</code> for a plain text frame.</p>
<p>The <a href="design-system.html">PRPL design system</a> runs alongside the scene.
Its <a href="examples/design_tokens_tui/main.prpl">token program</a> sets the terminal surface, text,
accent and motion timing. Try changing the glyphs in <code>symbols</code> below.</p>
"""


VAULT = """
<div class="lab-title"><div><small>05 / Arcade · WebAssembly</small><h1>Echo Vault</h1></div>
<a href="hopf-loom.html">Next · Hopf Loom →</a></div>
<p class="lab-deck">Destroy seven sentries and reach the green eastern gate. Hold R to rewind the last five seconds.</p>
<div id="arena" data-mode="loading">
  <div class="vault-screen">
    <canvas id="vault" width="512" height="288" tabindex="0" aria-label="First person arena. Press Enter to play. Controls below."></canvas>
    <div id="banner" hidden></div>
  </div>
  <div class="vault-bar">
    <button id="engage" class="hot" disabled>Compiling…</button>
    <button id="restart">Reset</button><button id="sound" aria-pressed="false">Sound off</button>
    <button id="expand">Full screen</button><span id="combat"></span>
  </div>
  <div class="vault-touch">
    <button data-control="q" aria-label="Turn left">↶</button><button data-control="w" aria-label="Forward">↑</button>
    <button data-control="e" aria-label="Turn right">↷</button><button data-control=" ">Fire</button>
    <button data-control="a" aria-label="Strafe left">←</button><button data-control="s" aria-label="Back">↓</button>
    <button data-control="d" aria-label="Strafe right">→</button><button data-control="r">Rewind</button>
  </div>
  <div class="vault-keys">WASD move · ← → turn · Space fire · R rewind · P pause · Drag to turn and fire</div>
</div>
"""

VAULT_NOTE = """
<h2>Change the arena while you play</h2>
<p>The browser compiles this PRPL source directly to WebAssembly. In <code>tile</code>, change
<code>b &gt; 1</code> to <code>b &gt; 3</code> to widen the central passage. Run your edit to restart.</p>
<p>PRPL traces each of 512 sight lines by stepping between grid boundaries. The same walls block movement and shots.
PRPL also handles pursuit, damage, pickups and victory. The browser draws textures, plays synthesized sound
and keeps 300 simulation ticks for rewind.</p>
<p>Red dots are sentries. A bright red eye warns of incoming fire. Green crosses restore health.
The gate opens when all seven sentries fall. Enter starts or pauses the game.</p>
"""


def write_experiments(out: Path, groups, sections):
    for asset in ("shader.js", "loom.vert", "loom.frag", "blood.wgsl",
                  "experiments.js", "experiment-worker.js", "loom-view.js", "loom.mp4", "loom.webp",
                  "bloom.solidcraft", "bloom.step", "blood.js", "blood-gpu.js", "blood-cpu.js", "horizon.js",
                  "bloody-good.webp", "bloody-good.mp4", "event-horizon.webp",
                  "vault.js", "vault-art.js", "vault-view.js","echo-vault.webp"):
        shutil.copy2(ROOT / "scripts/pages_assets" / asset, out / "assets" / asset)
    for name, title, content, notes in (
        ("hopf_loom", "Hopf Loom", LOOM, FILM),
        ("yesterday", "Yesterday", LIFE, LIFE_NOTE),
        ("bloody_good", "Bloody Good", BLOOD, BLOOD_NOTE),
        ("event_horizon", "Event Horizon", HORIZON, HORIZON_NOTE),
        ("echo_vault", "Echo Vault", VAULT, VAULT_NOTE),
    ):
        file = f"examples/{name}/main.prpl"
        path = name.replace("_", "-") + ".html"
        source = escape((ROOT / file).read_text(encoding="utf-8"))
        dictionary = f"examples/{name}/prpl.dict"
        spelling = f' · <a href="{dictionary}" download>prpl.dict</a>' if (ROOT / dictionary).is_file() else ""
        body = f"""<section class="experiment" data-name="{name}">
{content}
          <div class="lab-status"><span id="runtime" role="status">Starting PRPL in WebAssembly…</span>
          <a href="design-system.html">Design system</a>
          <a href="#source">Edit PRPL ↓</a></div>
          <pre id="failure" role="alert" hidden></pre>
{notes}
          <details id="source"><summary>Edit and run the PRPL source</summary>
          <p>Changes stay in this tab. The worker runs the same source with the current controls.</p>
          <textarea id="program" aria-label="PRPL source" spellcheck="false">{source}</textarea>
          <button id="run-source" class="hot">Run edits</button> <button id="restore">Restore original</button>
          <a href="{file}" download>Download source</a> · <a href="examples/{name}/pkg.toml" download>pkg.toml</a>{spelling}
          </details></section>"""
        page = page_shell(title, body, "", path, "Examples", groups, sections, [], ["assets/experiments.js"])
        (out / path).write_text(page, encoding="utf-8")
