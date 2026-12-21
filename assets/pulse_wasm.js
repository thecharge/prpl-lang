/* Real PRPL-in-WASM controller for site/pulse.html (PRPL Pulse Monitor & Benchmark Lab).
 * Executes examples/pulse/main.prpl directly inside compiled Rust prpl_wasm_web.wasm.
 */
import initPrpl, { prpl_run_vm_with_flags } from "../ide/pkg/prpl_wasm_web.js";

const root = document.getElementById("prpl-pulse-app");
if (root) {
  const state = {
    screen: "monitor",
    target: "web",
    workload: "particles",
    size: 2000,
    theme: "dark",
    contrast: "standard",
    motion: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "reduced" : "full",
    locale: "en",
    paused: false,
  };

  let pulseSource = "";
  let wasmReady = false;

  async function bootPulseWasm() {
    if (wasmReady) return;
    await initPrpl();
    const resp = await fetch("examples/pulse/main.prpl");
    pulseSource = await resp.text();
    wasmReady = true;
  }

  function runPulsePrpl() {
    const t0 = performance.now();
    const args = [
      "--json", state.screen, state.target, state.workload, String(state.size),
      state.theme, state.contrast, state.motion, state.locale, String(state.paused),
    ];
    const raw = prpl_run_vm_with_flags(
      pulseSource,
      "main.prpl",
      2,
      "{}",
      JSON.stringify({ args, stdin: [], environment: {} }),
      "",
      0,
    );
    const elapsedMs = Number((performance.now() - t0).toFixed(2));
    const out = JSON.parse(raw);
    if (out.exit_code !== 0) {
      throw new Error(out.stderr || "PRPL Pulse WASM error");
    }
    const parsed = JSON.parse(out.stdout);
    return { snap: parsed.snapshot, tui: parsed.tui, steps: out.steps, peak: out.peak_bytes, elapsedMs };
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

  function addRow(tbody, metric, val, source) {
    const tr = document.createElement("tr");
    for (const txt of [metric, val, source]) {
      const td = document.createElement("td");
      td.textContent = txt;
      tr.appendChild(td);
    }
    tbody.appendChild(tr);
  }

  function renderPulse() {
    if (!wasmReady) return;
    const { snap, tui, steps, peak, elapsedMs } = runPulsePrpl();
    const badge = document.getElementById("pulse-badge");
    const tuiHost = document.getElementById("pulse-tui-view");
    const monTable = document.getElementById("pulse-monitor-body");
    const labTable = document.getElementById("pulse-lab-body");
    const semOut = document.getElementById("pulse-semantics");
    const m = snap.monitor;
    const l = snap.lab;

    if (badge) {
      badge.textContent = `${snap.title} · ${snap.ladder.target} · Active: ${snap.ladder.active} · WASM: ${elapsedMs} ms (${steps} steps, ${peak} B peak)`;
    }
    if (tuiHost) {
      renderAnsiToNode(tuiHost, tui);
    }
    if (monTable) {
      monTable.replaceChildren();
      addRow(monTable, "System CPU", m.system_cpu_source === "Unavailable" ? "Unavailable" : "Live", m.system_cpu_source);
      addRow(monTable, "Pulse CPU", m.pulse_cpu_source === "Unavailable" ? "Unavailable" : "< 1%", m.pulse_cpu_source);
      addRow(monTable, "PRPL Counted Memory", `${m.prpl_counted_bytes} B live / ${m.prpl_peak_bytes} B peak`, m.prpl_memory_source);
      addRow(monTable, "OS Memory (RSS)", m.os_memory_source === "Unavailable" ? "Unavailable" : `${m.os_memory_bytes} B`, m.os_memory_source);
      addRow(monTable, "Frame Time", `p50=${m.frame_p50_ms}ms · p95=${m.frame_p95_ms}ms · p99=${m.frame_p99_ms}ms`, m.frame_source);
      addRow(monTable, "Power", m.power_source === "Unavailable" ? "Unavailable" : "Active", m.power_source);
      addRow(monTable, "Efficiency", m.efficiency_source === "Unavailable" ? "Unavailable" : "Active", m.efficiency_source);
    }
    if (labTable) {
      labTable.replaceChildren();
      addRow(labTable, "Workload", `${l.workload} (N=${l.size}, ${l.repetitions} reps)`, "Measured");
      addRow(labTable, "Throughput", `${l.items_per_sec} items/s (median ${l.median_us} µs, spread ${l.spread_us} µs)`, "Measured");
      addRow(labTable, "Items per Joule", l.items_per_joule < 0 ? "Unavailable" : String(l.items_per_joule), l.items_per_joule_source);
      addRow(labTable, "Checksum Agreement", `${l.checksum_agreed} (scalar=${l.scalar_checksum}, gpu/simd=${l.gpu_simd_checksum})`, "Measured");
    }
    if (semOut) {
      semOut.textContent = JSON.stringify({ engine: "PRPL Tier-0 VM (WASM)", paused: snap.paused, ladder: snap.ladder, semantics: snap.semantics }, null, 2);
    }
  }

  const ACTIONS = {
    target: (v) => { state.target = v; },
    workload: (v) => { state.workload = v; },
    screen: (v) => { state.screen = v; },
    pause: () => { state.paused = !state.paused; },
    locale: () => { state.locale = state.locale === "en" ? "bg" : "en"; },
    run: () => {},
  };

  function syncPressed() {
    root.querySelectorAll('button[data-action="target"]').forEach((b) => {
      const on = b.dataset.val === state.target;
      b.classList.toggle("on", on);
      b.setAttribute("aria-pressed", String(on));
    });
    root.querySelectorAll('button[data-action="workload"]').forEach((b) => {
      const on = b.dataset.val === state.workload;
      b.classList.toggle("on", on);
      b.setAttribute("aria-pressed", String(on));
    });
    root.querySelectorAll('button[data-action="pause"]').forEach((b) => {
      b.setAttribute("aria-pressed", String(state.paused));
    });
  }

  root.addEventListener("click", (ev) => {
    const btn = ev.target.closest("button[data-action]");
    if (!btn) return;
    const fn = ACTIONS[btn.dataset.action];
    if (fn) fn(btn.dataset.val);
    syncPressed();
    renderPulse();
  });

  const KEY_TARGETS = ["tui", "web", "desktop", "mobile", "embedded", "gpu"];
  document.addEventListener("keydown", (ev) => {
    if (ev.target && /INPUT|TEXTAREA|SELECT/.test(ev.target.tagName)) return;
    if (ev.key >= "1" && ev.key <= "6") {
      state.target = KEY_TARGETS[Number(ev.key) - 1];
    } else if (ev.key === " ") {
      ev.preventDefault();
      state.paused = !state.paused;
    } else if (ev.key === "r" || ev.key === "R") {
      state.screen = "lab";
    } else if (ev.key === "l" || ev.key === "L") {
      state.locale = state.locale === "en" ? "bg" : "en";
    } else {
      return;
    }
    syncPressed();
    renderPulse();
  });

  root.addEventListener("input", (ev) => {
    if (ev.target.id === "pulse-size") {
      state.size = Number(ev.target.value);
      renderPulse();
    }
  });

  bootPulseWasm().then(() => {
    syncPressed();
    renderPulse();
  }).catch((err) => {
    const badge = document.getElementById("pulse-badge");
    if (badge) badge.textContent = `PRPL Pulse WASM init error: ${err}`;
  });
}
