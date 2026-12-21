/* Real PRPL-in-WASM controller for site/opentui-rune.html.
 * Executes examples/opentui_rune_adapter/main.prpl live inside prpl_wasm_web.wasm.
 */
import initPrpl, { prpl_run_vm_with_flags } from "../ide/pkg/prpl_wasm_web.js";

const root = document.getElementById("prpl-otui-app");
if (root) {
  let prplSource = "";
  let wasmReady = false;
  const eventLog = [];

  async function bootWasm() {
    if (wasmReady) return;
    await initPrpl();
    const resp = await fetch("examples/opentui_rune_adapter/main.prpl");
    prplSource = await resp.text();
    wasmReady = true;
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

  function runAdapter() {
    if (!wasmReady) return;
    const t0 = performance.now();
    const evArg = eventLog.length ? eventLog.join(",") : "init";
    const raw = prpl_run_vm_with_flags(
      prplSource,
      "main.prpl",
      2,
      "{}",
      JSON.stringify({ args: ["--json", evArg], stdin: [], environment: {} }),
      "",
      0,
    );
    const ms = Number((performance.now() - t0).toFixed(2));
    const out = JSON.parse(raw);
    if (out.exit_code !== 0) throw new Error(out.stderr || "OpenTUI+Rune WASM error");
    const snap = JSON.parse(out.stdout);

    const badge = document.getElementById("otui-badge");
    const title = document.getElementById("otui-term-title");
    const view = document.getElementById("otui-tui-view");
    const insp = document.getElementById("otui-inspector");
    const d = snap.diff;
    if (badge) {
      badge.textContent = `OpenTUI + Rune WASM · ${ms} ms · Diff saved ${d.saved_pct}% (${d.dirty_cells}/${d.total_cells} cells) · Focus: ${snap.state.focus_id} · Peak ${out.peak_bytes} B`;
    }
    if (title) {
      title.textContent = `PRPL WASM · ${snap.state.vw}x${snap.state.vh} · DEC2031=${snap.semantics.dec_2031_mode} · ${out.steps} steps`;
    }
    if (view) renderAnsiToNode(view, snap.tui);
    if (insp) {
      insp.textContent = JSON.stringify({
        engine: snap.engine,
        diff: snap.diff,
        spring_y: snap.spring_y,
        semantics: snap.semantics,
        layout_rects: snap.layout_rects,
      }, null, 2);
    }
    root.querySelectorAll('button[data-ev^="tab_"]').forEach((b) => {
      const on = b.dataset.ev === `tab_${snap.state.active_tab}`;
      b.classList.toggle("on", on);
      b.setAttribute("aria-pressed", String(on));
    });
  }

  function dispatchEvent(evName) {
    eventLog.push(evName);
    if (eventLog.length > 48) eventLog.splice(0, eventLog.length - 48);
    runAdapter();
  }

  root.addEventListener("click", (ev) => {
    const btn = ev.target.closest("button[data-ev]");
    if (btn) {
      dispatchEvent(btn.dataset.ev);
      return;
    }
    const tui = ev.target.closest("#otui-tui-view");
    if (tui) {
      const rect = tui.getBoundingClientRect();
      const col = Math.max(0, Math.floor(((ev.clientX - rect.left) / Math.max(1, rect.width)) * 96));
      const row = Math.max(0, Math.floor(((ev.clientY - rect.top) / Math.max(1, rect.height)) * 12));
      dispatchEvent(`click:${col}:${row}`);
    }
  });

  const KEYS = {
    "1": "tab_0", "2": "tab_1", "3": "tab_2", "4": "tab_3",
    ArrowUp: "up", ArrowDown: "down", PageDown: "page_down",
    "+": "slider_up", "=": "slider_up", "-": "slider_dn",
    c: "clock_50ms", u: "undo", t: "theme", f: "filter",
  };
  document.addEventListener("keydown", (ev) => {
    if (ev.target && /INPUT|TEXTAREA|SELECT/.test(ev.target.tagName)) return;
    const mapped = KEYS[ev.key] || KEYS[ev.key.toLowerCase()];
    if (!mapped) return;
    ev.preventDefault();
    dispatchEvent(mapped);
  });

  bootWasm().then(runAdapter).catch((err) => {
    const badge = document.getElementById("otui-badge");
    if (badge) badge.textContent = `OpenTUI+Rune WASM init error: ${err}`;
  });
}
