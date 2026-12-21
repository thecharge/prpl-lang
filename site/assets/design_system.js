/* Real PRPL-in-WASM Studio controller for site/design-system.html.
 * Executes examples/design_tokens_tui/main.prpl inside compiled Rust prpl_wasm_web.wasm.
 * Features: 24-bit TrueColor ANSI btop rendering, live spring animation, keyboard shortcuts, ARIA state.
 */
import initPrpl, { prpl_run_vm_with_flags } from "../ide/pkg/prpl_wasm_web.js";

const root = document.getElementById("prpl-design-lab");
if (root) {
  const state = {
    theme: "dark",
    contrast: "standard",
    motion: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "reduced" : "full",
    locale: "en",
    target: "tui",
    screen: "control",
    temp: 21,
    eco: false,
    mode: "auto",
    k: 700,
    zeta: 90,
    alpha: 75,
  };

  let prplSource = "";
  let wasmReady = false;
  let lastSpringPts = [];
  let animHandle = 0;

  async function bootPrplWasm() {
    if (wasmReady) return;
    await initPrpl();
    const resp = await fetch("examples/design_tokens_tui/main.prpl");
    prplSource = await resp.text();
    wasmReady = true;
  }

  function runPrplDesignEngine() {
    const args = [
      "--json", state.theme, state.contrast, state.motion, state.locale,
      state.screen, String(state.temp), String(state.eco), state.mode,
      String(state.k), String(state.zeta), String(state.alpha),
    ];
    const raw = prpl_run_vm_with_flags(
      prplSource,
      "main.prpl",
      2,
      "{}",
      JSON.stringify({ args, stdin: [], environment: {} }),
      "",
      0,
    );
    const out = JSON.parse(raw);
    if (out.exit_code !== 0) {
      throw new Error(out.stderr || "PRPL WASM execution failed");
    }
    return { data: JSON.parse(out.stdout), steps: out.steps, peak: out.peak_bytes };
  }

  function renderAnsiToNode(container, ansiText) {
    container.replaceChildren();
    const re = /\x1b\[(?:38;2;(\d+);(\d+);(\d+)|0)m/g;
    let last = 0;
    let color = "";
    let m;
    while ((m = re.exec(ansiText)) !== null) {
      if (m.index > last) {
        const span = document.createElement("span");
        if (color) span.style.color = color;
        span.textContent = ansiText.slice(last, m.index);
        container.appendChild(span);
      }
      color = m[1] ? `rgb(${m[1]}, ${m[2]}, ${m[3]})` : "";
      last = re.lastIndex;
    }
    if (last < ansiText.length) {
      const span = document.createElement("span");
      if (color) span.style.color = color;
      span.textContent = ansiText.slice(last);
      container.appendChild(span);
    }
  }

  function playSpringPuck() {
    const puck = document.getElementById("ds-spring-puck");
    if (!puck || !lastSpringPts.length) return;
    cancelAnimationFrame(animHandle);
    if (state.motion === "none") {
      puck.style.transform = "translateX(220px)";
      return;
    }
    const durMs = state.motion === "reduced" ? 120 : 480;
    const t0 = performance.now();
    const step = (now) => {
      const u = Math.min(1, (now - t0) / durMs);
      const idx = Math.min(lastSpringPts.length - 1, Math.floor(u * (lastSpringPts.length - 1)));
      const y = lastSpringPts[idx];
      puck.style.transform = `translateX(${(y * 220).toFixed(1)}px)`;
      if (u < 1) animHandle = requestAnimationFrame(step);
    };
    puck.style.transform = "translateX(0px)";
    animHandle = requestAnimationFrame(step);
  }

  function renderSpringSvg(spring) {
    const svg = document.getElementById("ds-spring-svg");
    const stats = document.getElementById("ds-spring-stats");
    const lut = document.getElementById("ds-spring-lut");
    if (!svg || !stats || !lut) return;
    lastSpringPts = spring.pts;
    const pts = spring.pts.map((y, i) => `${(28 + (i / 20) * 380).toFixed(1)},${(128 - y * 92).toFixed(1)}`);
    const ns = "http://www.w3.org/2000/svg";
    const mk = (tag, attrs, txt) => {
      const el = document.createElementNS(ns, tag);
      for (const [ak, av] of Object.entries(attrs)) el.setAttribute(ak, String(av));
      if (txt) el.textContent = txt;
      return el;
    };
    svg.replaceChildren(
      mk("rect", { x: 0, y: 0, width: 430, height: 156, rx: 6, fill: "var(--c-paper, #242424)" }),
      mk("line", { x1: 28, y1: 36, x2: 408, y2: 36, stroke: "var(--c-line, #666666)", "stroke-dasharray": "4 4" }),
      mk("line", { x1: 28, y1: 128, x2: 408, y2: 128, stroke: "var(--c-line, #666666)" }),
      mk("text", { x: 6, y: 40, fill: "var(--c-dim, #b9babb)", "font-size": 10 }, "1.0"),
      mk("text", { x: 6, y: 132, fill: "var(--c-dim, #b9babb)", "font-size": 10 }, "0.0"),
      mk("polyline", { fill: "none", stroke: "var(--c-accent, #f8bb5c)", "stroke-width": 2.5, points: pts.join(" ") }),
    );
    stats.textContent = `PRPL WASM: ω = ${(spring.w0_x10 / 10).toFixed(1)} rad/s · settle ≈ ${spring.settle_ms} ms · motion = ${state.motion}`;
    lut.textContent = `MCU Q2.14 LUT (from PRPL): {${spring.q214.join(", ")}}`;
  }

  function renderPaletteStrip(tok) {
    const strip = document.getElementById("ds-palette-strip");
    if (!strip) return;
    strip.replaceChildren();
    const items = [
      ["surface", tok.surface.hex, tok.surface_565],
      ["text", tok.text.hex, tok.text_565],
      ["accent", tok.accent.hex, tok.accent_565],
      ["teal", tok.ok.hex, tok.ok_565],
    ];
    for (const [name, hex, c565] of items) {
      const chip = document.createElement("div");
      chip.className = "ds-chip";
      const dot = document.createElement("span");
      dot.className = "ds-chip-dot";
      dot.style.background = hex;
      const lbl = document.createElement("span");
      lbl.textContent = `${name} ${hex} (${c565})`;
      chip.append(dot, lbl);
      strip.appendChild(chip);
    }
  }

  function renderAll() {
    if (!wasmReady) return;
    const { data, steps, peak } = runPrplDesignEngine();
    const host = document.getElementById("ds-target-preview");
    const semOut = document.getElementById("ds-semantics-out");
    const swatch = document.getElementById("ds-contrast-swatch");
    const cOut = document.getElementById("ds-contrast-out");
    const titleBar = document.getElementById("ds-term-title");

    const views = {
      tui: data.tui,
      web: data.web_css,
      desktop: data.desktop_slint,
      lvgl: data.embedded_lvgl,
      micro: data.micro_ch32v003,
    };
    const pre = document.createElement("pre");
    pre.className = "ds-tui-box";
    pre.style.background = data.tokens.surface.hex;
    pre.style.color = data.tokens.text.hex;
    pre.style.borderColor = "transparent";
    renderAnsiToNode(pre, views[state.target] || data.tui);
    if (host) host.replaceChildren(pre);
    if (titleBar) titleBar.textContent = `PRPL WASM · ${state.target.toUpperCase()} · ${steps} steps · ${peak} B peak`;
    if (semOut) semOut.textContent = JSON.stringify({ engine: data.engine, steps, peak_bytes: peak, semantics: data.semantics, state: data.state }, null, 2);
    if (swatch) {
      swatch.style.background = data.tokens.surface.hex;
      swatch.style.color = data.tokens.text.hex;
      swatch.style.borderColor = data.tokens.accent.hex;
      const tr = Number(data.tokens.text_ratio).toFixed(1);
      swatch.textContent = `PRPL WASM: Text ${tr}:1 (${Number(tr) >= 7 ? "AAA" : "AA"}) · Accent RGB565=0x${data.composite.rgb565.toString(16).toUpperCase().padStart(4, "0")}`;
    }
    if (cOut) {
      cOut.textContent = `α=${data.composite.alpha.toFixed(2)} · GPU WGSL == CPU Fallback: ${data.composite.gpu_cpu_parity} · ${steps} VM steps · ${peak} B peak`;
    }
    renderPaletteStrip(data.tokens);
    renderSpringSvg(data.spring);
  }

  const NEXT_MOTION = { full: "reduced", reduced: "none", none: "full" };
  const NEXT_MODE = { auto: "heat", heat: "cool", cool: "auto" };
  const ACTIONS = {
    target: (v) => { state.target = v; },
    screen: (v) => { state.screen = v; },
    theme: () => { state.theme = state.theme === "dark" ? "light" : "dark"; },
    contrast: () => { state.contrast = state.contrast === "standard" ? "more" : "standard"; },
    motion: () => { state.motion = NEXT_MOTION[state.motion]; },
    locale: () => { state.locale = state.locale === "en" ? "bg" : "en"; },
    "temp-up": () => { state.temp = Math.min(30, state.temp + 1); },
    "temp-dn": () => { state.temp = Math.max(16, state.temp - 1); },
    eco: () => { state.eco = !state.eco; },
    mode: () => { state.mode = NEXT_MODE[state.mode]; },
    "confirm-reset": () => { state.screen = "control"; state.temp = 21; state.eco = false; state.mode = "auto"; },
    "play-spring": () => { playSpringPuck(); },
    "preset-spring": (v) => {
      state.k = v === "default" ? 700 : 800;
      state.zeta = v === "default" ? 90 : 60;
      const kEl = document.getElementById("ds-k");
      const zEl = document.getElementById("ds-zeta");
      if (kEl) kEl.value = String(state.k);
      if (zEl) zEl.value = String(state.zeta / 100);
    },
  };

  function syncPressed() {
    root.querySelectorAll('button[data-action="target"]').forEach((b) => {
      const on = b.dataset.val === state.target;
      b.classList.toggle("on", on);
      b.setAttribute("aria-pressed", String(on));
    });
    root.querySelectorAll('button[data-action="screen"]').forEach((b) => {
      const on = b.dataset.val === state.screen;
      b.classList.toggle("on", on);
      b.setAttribute("aria-pressed", String(on));
    });
  }

  root.addEventListener("click", (ev) => {
    const btn = ev.target.closest("button[data-action]");
    if (!btn) return;
    const handler = ACTIONS[btn.dataset.action];
    if (handler) handler(btn.dataset.val);
    syncPressed();
    if (btn.dataset.action !== "play-spring") renderAll();
  });

  const KEY_MAP = {
    "1": ["target", "tui"], "2": ["target", "web"], "3": ["target", "desktop"],
    "4": ["target", "lvgl"], "5": ["target", "micro"],
    "+": ["temp-up"], "=": ["temp-up"], "-": ["temp-dn"],
    e: ["eco"], m: ["mode"], t: ["theme"], c: ["contrast"], l: ["locale"],
  };
  document.addEventListener("keydown", (ev) => {
    if (ev.target && /INPUT|TEXTAREA|SELECT/.test(ev.target.tagName)) return;
    const pair = KEY_MAP[ev.key.toLowerCase()] || KEY_MAP[ev.key];
    if (!pair) return;
    ev.preventDefault();
    ACTIONS[pair[0]](pair[1]);
    syncPressed();
    renderAll();
  });

  root.addEventListener("input", (ev) => {
    const id = ev.target.id;
    if (id === "ds-k") state.k = Number(ev.target.value);
    else if (id === "ds-zeta") state.zeta = Math.round(Number(ev.target.value) * 100);
    else if (id === "ds-alpha") state.alpha = Math.round(Number(ev.target.value) * 100);
    renderAll();
  });

  bootPrplWasm().then(() => { renderAll(); playSpringPuck(); }).catch((err) => {
    const host = document.getElementById("ds-target-preview");
    if (host) host.textContent = `PRPL WASM init error: ${err}`;
  });
}
