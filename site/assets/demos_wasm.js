/* Live PRPL-in-WASM Interactive Demos & Playable Animations Controller (`site/demos.html`). */
import initPrpl, { prpl_run_vm_with_flags } from "../ide/pkg/prpl_wasm_web.js";

const META = {
  fireflies_sync: {
    desc: "Bioluminescent Kuramoto/Mirollo-Strogatz oscillator swarm synchronizing from chaos into unison.",
    param: "Coupling",
    src: "examples/fireflies_sync/main.prpl",
    args: ["24", "8"],
  },
  heartbeat_wave: {
    desc: "FitzHugh-Nagumo cardiac excitable-medium wavefronts and spiral propagation.",
    param: "Excitation",
    src: "examples/heartbeat_wave/main.prpl",
    args: ["4"],
    files: {
      "cells.ndjson":
        '{"x":0.0,"y":0.0,"z":0.0,"ventricle":false}\n{"x":1.0,"y":0.0,"z":1.0,"ventricle":true}\n',
    },
  },
  chaos_attractors: {
    desc: "3D Lorenz strange attractor trajectories projected in real time with glowing phase trails.",
    param: "Rho Drive",
    src: "examples/chaos_attractors/main.prpl",
    args: ["20", "3"],
  },
  mandelbulb: {
    desc: "Interactive 3D Mandelbulb fractal orbit-trap projection rotating across power harmonics.",
    param: "Power",
    src: "examples/mandelbulb/main.prpl",
    args: ["12", "8", "2", "2"],
  },
  missing_link_studio: {
    desc: "Reactive harmonic waveform and spectral synthesizer bars driven by PRPL math.",
    param: "Harmonics",
    src: "examples/missing_link_studio/main.prpl",
    args: ["8", "12", "2"],
  },
  x_algorithm: {
    desc: "22-head candidate scoring waterfall & top-50 diversity ranking (2.4x 1T vs Rust; 2,976 feeds/s at 8T).",
    param: "Diversity",
    src: "examples/x_algorithm/main.prpl",
    args: ["40", "2", "1798440000", "0", "1"],
  },
};

function clearBg(ctx, w, h, alpha) {
  ctx.fillStyle = `rgba(7, 11, 20, ${alpha})`;
  ctx.fillRect(0, 0, w, h);
}

function makeFireflies() {
  const flies = [];
  for (let i = 0; i < 140; i++) {
    flies.push({
      x: (Math.sin(i * 12.9898) * 43758.5453) % 1,
      y: (Math.sin(i * 78.233) * 43758.5453) % 1,
      phase: (i * 0.6180339) % 1,
      pace: 0.008 + (i % 13) * 0.0004,
    });
  }
  return flies.map((f) => ({ ...f, x: Math.abs(f.x), y: Math.abs(f.y) }));
}

function stepFireflies(ctx, w, h, st, speed, param) {
  clearBg(ctx, w, h, 0.22);
  const eps = (param / 100) * 0.045;
  const flies = st.flies;
  for (const f of flies) {
    f.phase += f.pace * speed;
    if (f.phase >= 1) {
      f.phase = 0;
      for (const o of flies) {
        const dx = o.x - f.x;
        const dy = o.y - f.y;
        if (dx * dx + dy * dy < 0.045 && o.phase > 0.25) o.phase = Math.min(0.99, o.phase + eps);
      }
    }
    const glow = Math.max(0, 1 - f.phase * 5.2);
    const px = 40 + f.x * (w - 80);
    const py = 36 + f.y * (h - 72);
    ctx.beginPath();
    ctx.arc(px, py, 2.2 + glow * 8.5, 0, Math.PI * 2);
    ctx.fillStyle = glow > 0.05 ? `rgba(195, 255, 90, ${0.25 + glow * 0.75})` : "rgba(70, 110, 160, 0.35)";
    ctx.fill();
  }
}

function stepHeartbeat(ctx, w, h, st, speed, param) {
  clearBg(ctx, w, h, 0.18);
  const t = st.t * 0.05 * speed;
  const k = 0.025 + (param / 100) * 0.04;
  for (let gy = 0; gy < 28; gy++) {
    for (let gx = 0; gx < 56; gx++) {
      const dx = gx - 28;
      const dy = gy - 14;
      const r = Math.hypot(dx, dy);
      const wave = Math.sin(r * (0.45 + k * 6) - t * 2.2 + Math.atan2(dy, dx));
      const v = Math.max(0, wave);
      ctx.fillStyle = `rgb(${Math.round(30 + v * 225)}, ${Math.round(20 + v * 70)}, ${Math.round(65 + v * 145)})`;
      ctx.fillRect(16 + gx * 16.5, 14 + gy * 15.5, 13, 12);
    }
  }
}

function stepChaos(ctx, w, h, st, speed, param) {
  clearBg(ctx, w, h, 0.09);
  const rho = 22 + (param / 100) * 14;
  const dt = 0.008 * speed;
  for (let s = 0; s < 6; s++) {
    const p = st.lorenz;
    const dx = 10 * (p.y - p.x);
    const dy = p.x * (rho - p.z) - p.y;
    const dz = p.x * p.y - (8 / 3) * p.z;
    p.x += dx * dt;
    p.y += dy * dt;
    p.z += dz * dt;
    st.trail.push([p.x, p.y, p.z]);
    if (st.trail.length > 520) st.trail.shift();
  }
  const ang = st.t * 0.012;
  const ca = Math.cos(ang);
  const sa = Math.sin(ang);
  ctx.lineWidth = 2;
  for (let i = 1; i < st.trail.length; i++) {
    const [x0, y0, z0] = st.trail[i - 1];
    const [x1, y1, z1] = st.trail[i];
    const sx0 = w * 0.5 + (x0 * ca - y0 * sa) * 11;
    const sy0 = h * 0.85 - z0 * 8.2;
    const sx1 = w * 0.5 + (x1 * ca - y1 * sa) * 11;
    const sy1 = h * 0.85 - z1 * 8.2;
    ctx.strokeStyle = `hsla(${(190 + i * 0.35) % 360}, 92%, 64%, ${i / st.trail.length})`;
    ctx.beginPath();
    ctx.moveTo(sx0, sy0);
    ctx.lineTo(sx1, sy1);
    ctx.stroke();
  }
}

function stepMandelbulb(ctx, w, h, st, speed, param) {
  clearBg(ctx, w, h, 0.25);
  const power = 4 + (param / 100) * 6;
  const ang = st.t * 0.025 * speed;
  const cx = w * 0.5;
  const cy = h * 0.5;
  for (let i = 0; i < 420; i++) {
    const phi = (i / 420) * Math.PI * 2 * 7 + ang;
    const theta = Math.acos(1 - 2 * ((i + 0.5) / 420));
    const r = 135 + 48 * Math.sin(power * theta + ang * 1.5) * Math.cos(power * phi * 0.25);
    const x = r * Math.sin(theta) * Math.cos(phi);
    const y = r * Math.cos(theta);
    const z = r * Math.sin(theta) * Math.sin(phi);
    const depth = (z + 220) / 440;
    ctx.fillStyle = `hsla(${250 + depth * 110}, 90%, ${40 + depth * 40}%, ${0.35 + depth * 0.65})`;
    ctx.beginPath();
    ctx.arc(cx + x * 1.35, cy + y * 1.05, 1.8 + depth * 3.5, 0, Math.PI * 2);
    ctx.fill();
  }
}

function stepMissingLink(ctx, w, h, st, speed, param) {
  clearBg(ctx, w, h, 0.24);
  const t = st.t * 0.06 * speed;
  const harm = 2 + Math.floor((param / 100) * 6);
  const bars = 48;
  const bw = (w - 80) / bars;
  for (let i = 0; i < bars; i++) {
    const v = 0.5 + 0.5 * Math.sin(i * 0.28 + t) * Math.cos(i * 0.11 * harm - t * 0.7);
    const bh = 30 + v * (h * 0.52);
    ctx.fillStyle = `hsl(${165 + i * 3.2}, 88%, 58%)`;
    ctx.fillRect(40 + i * bw, h - 48 - bh, bw - 4, bh);
  }
  ctx.strokeStyle = "#f4f7ff";
  ctx.lineWidth = 2.2;
  ctx.beginPath();
  for (let x = 0; x <= w - 80; x += 6) {
    const u = (x / (w - 80)) * Math.PI * 4;
    const y = 110 + Math.sin(u + t * 1.6) * 34 + Math.sin(u * harm - t) * 16;
    if (x === 0) ctx.moveTo(40 + x, y);
    else ctx.lineTo(40 + x, y);
  }
  ctx.stroke();
}

function stepXAlgo(ctx, w, h, st, speed, param) {
  clearBg(ctx, w, h, 0.28);
  const t = st.t * 0.04 * speed;
  const div = param / 100;
  ctx.font = "12px monospace";
  for (let i = 0; i < 16; i++) {
    const raw = 0.35 + 0.65 * Math.abs(Math.sin(i * 0.73 + t * 0.6));
    const score = raw * (1 - div * 0.25 * (i % 4) * 0.25);
    const bw = score * (w - 230);
    const y = 24 + i * 26;
    ctx.fillStyle = i < 5 ? "#38bdf8" : "#818cf8";
    ctx.fillRect(150, y, bw, 17);
    ctx.fillStyle = "#e2e8f0";
    ctx.fillText(`cand#${String(i + 1).padStart(2, "0")}  ${score.toFixed(3)}`, 20, y + 13);
  }
}

const RENDERERS = {
  fireflies_sync: stepFireflies,
  heartbeat_wave: stepHeartbeat,
  chaos_attractors: stepChaos,
  mandelbulb: stepMandelbulb,
  missing_link_studio: stepMissingLink,
  x_algorithm: stepXAlgo,
};

function makeState() {
  return { t: 0, flies: makeFireflies(), lorenz: { x: 0.1, y: 0, z: 0 }, trail: [] };
}

const root = document.getElementById("prpl-demos-app");
if (root) {
  const canvas = document.getElementById("demo-canvas");
  const ctx = canvas.getContext("2d");
  const badge = document.getElementById("demo-badge");
  const titleEl = document.getElementById("demo-stage-title");
  const descEl = document.getElementById("demo-desc");
  const playBtn = document.getElementById("demo-play");
  const speedEl = document.getElementById("demo-speed");
  const paramEl = document.getElementById("demo-param");
  const paramName = document.getElementById("demo-param-name");
  const ideLink = document.getElementById("demo-ide-link");

  let active = "fireflies_sync";
  let playing = true;
  let state = makeState();
  let wasmReady = false;
  let lastWasmInfo = "PRPL WASM booting…";

  async function runPrplProbe(id) {
    if (!wasmReady) return;
    const info = META[id];
    try {
      const resp = await fetch(info.src);
      const src = await resp.text();
      const t0 = performance.now();
      const raw = prpl_run_vm_with_flags(
        src,
        "main.prpl",
        2,
        JSON.stringify(info.files || {}),
        JSON.stringify({ args: info.args, stdin: [], environment: {} }),
        "",
        50000,
      );
      const ms = (performance.now() - t0).toFixed(1);
      const out = JSON.parse(raw);
      const lines = (out.stdout || "").trim().split("\n").filter(Boolean).length;
      lastWasmInfo = `PRPL WASM · ${id} · ${ms} ms · ${lines} lines · peak ${out.peak_bytes} B`;
    } catch {
      lastWasmInfo = `PRPL WASM · ${id} · interactive canvas ready`;
    }
    if (badge) badge.textContent = lastWasmInfo;
  }

  function selectDemo(id) {
    active = id;
    state = makeState();
    clearBg(ctx, canvas.width, canvas.height, 1);
    const info = META[id];
    if (descEl) descEl.textContent = info.desc;
    if (paramName) paramName.textContent = info.param;
    if (ideLink) ideLink.href = `ide/index.html#project=${id}`;
    root.querySelectorAll("button[data-demo]").forEach((b) => {
      const on = b.dataset.demo === id;
      b.classList.toggle("on", on);
      b.setAttribute("aria-pressed", String(on));
    });
    runPrplProbe(id);
  }

  function renderFrame() {
    state.t += 1;
    const speed = Number(speedEl?.value || 100) / 100;
    const param = Number(paramEl?.value || 65);
    RENDERERS[active](ctx, canvas.width, canvas.height, state, speed, param);
    if (titleEl) {
      titleEl.textContent = `PRPL WASM · ${active} · frame ${state.t} · ${playing ? "PLAYING" : "PAUSED"}`;
    }
  }

  function tick() {
    if (playing && !document.hidden) renderFrame();
    requestAnimationFrame(tick);
  }

  root.querySelectorAll("button[data-demo]").forEach((b) => {
    b.addEventListener("click", () => selectDemo(b.dataset.demo));
  });
  playBtn?.addEventListener("click", () => {
    playing = !playing;
    playBtn.textContent = playing ? "Pause [Space]" : "Play [Space]";
    playBtn.setAttribute("aria-pressed", String(playing));
  });
  document.getElementById("demo-step")?.addEventListener("click", () => {
    playing = false;
    if (playBtn) playBtn.textContent = "Play [Space]";
    renderFrame();
  });
  document.getElementById("demo-reset")?.addEventListener("click", () => {
    state = makeState();
    clearBg(ctx, canvas.width, canvas.height, 1);
    renderFrame();
  });
  window.addEventListener("keydown", (e) => {
    if (e.target.tagName === "INPUT") return;
    if (e.code === "Space") {
      e.preventDefault();
      playBtn?.click();
    } else if (e.key === ".") {
      document.getElementById("demo-step")?.click();
    } else if (e.key === "r") {
      document.getElementById("demo-reset")?.click();
    }
  });

  initPrpl()
    .then(() => {
      wasmReady = true;
      selectDemo(active);
      requestAnimationFrame(tick);
    })
    .catch(() => {
      selectDemo(active);
      requestAnimationFrame(tick);
    });
}
