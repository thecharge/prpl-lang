// All climate changes pass through main.prpl. Keep DOM nodes stable for keyboard users.
import initPrpl, { prpl_run_vm_with_flags } from "../ide/pkg/prpl_wasm_web.js";

const root = document.getElementById("prpl-design-lab");
if (root) {
  const state = {
    theme: "dark",
    contrast: "standard",
    motion: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "reduced" : "full",
    locale: "en",
    notice: "",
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
  let result;
  let animHandle = 0;

  async function bootPrplWasm() {
    if (wasmReady) return;
    await initPrpl();
    const resp = await fetch("examples/design_tokens_tui/main.prpl");
    if (!resp.ok) throw Error("Controller source unavailable");
    prplSource = await resp.text();
    wasmReady = true;
  }

  function runPrplDesignEngine(key) {
    const args = [
      "--json", state.theme, state.contrast, state.motion, state.locale,
      state.screen, String(state.temp), String(state.eco), state.mode,
      String(state.k), String(state.zeta), String(state.alpha), state.notice, ...(key ? [key] : []),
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
    const puck = byId("ds-spring-puck");
    const { pts, duration_ms: duration } = result.data.spring;
    const travel = Math.max(0, (puck.parentElement.clientWidth - 24) / 1.4);
    const start = performance.now();
    cancelAnimationFrame(animHandle);
    function frame(now) {
      const t = duration ? Math.min(1, Math.max(0, (now - start) / duration)) : 1;
      const sample = pts[Math.round(t * (pts.length - 1))];
      puck.style.opacity = state.motion === "reduced" ? sample : 1;
      puck.style.transform = "translateX(" + (state.motion === "full" ? sample : 1) * travel + "px)";
      if (t < 1) animHandle = requestAnimationFrame(frame);
    }
    frame(start);
  }

  function renderSpringSvg(spring) {
    const svg = document.getElementById("ds-spring-svg");
    const stats = document.getElementById("ds-spring-stats");
    const lut = document.getElementById("ds-spring-lut");
    if (!svg || !stats || !lut) return;
    const pts = spring.pts.map((y, i) => `${(28 + (i / 20) * 380).toFixed(1)},${(128 - y * 80).toFixed(1)}`);
    const ns = "http://www.w3.org/2000/svg";
    const mk = (tag, attrs, txt) => {
      const el = document.createElementNS(ns, tag);
      for (const [ak, av] of Object.entries(attrs)) el.setAttribute(ak, String(av));
      if (txt) el.textContent = txt;
      return el;
    };
    svg.replaceChildren(
      mk("rect", { x: 0, y: 0, width: 430, height: 156, rx: 6, fill: "var(--c-paper, #242424)" }),
      mk("line", { x1: 28, y1: 48, x2: 408, y2: 48, stroke: "var(--c-line, #666666)", "stroke-dasharray": "4 4" }),
      mk("line", { x1: 28, y1: 128, x2: 408, y2: 128, stroke: "var(--c-line, #666666)" }),
      mk("text", { x: 6, y: 51, fill: "var(--c-dim, #b9babb)", "font-size": 10 }, "1.0"),
      mk("text", { x: 6, y: 132, fill: "var(--c-dim, #b9babb)", "font-size": 10 }, "0.0"),
      mk("polyline", { fill: "none", stroke: "var(--c-accent, #f8bb5c)", "stroke-width": 2.5, points: pts.join(" ") }),
    );
    stats.textContent = `${state.motion} · ${spring.duration_ms} ms · k = ${spring.k} · ζ = ${spring.damping} · sampled peak ${Math.max(...spring.pts)}`;
    lut.textContent = `MCU Q2.14 LUT (from PRPL): {${spring.q214.join(", ")}}`;
  }

  function renderPaletteStrip(tok) {
    const strip = document.getElementById("ds-palette-strip");
    if (!strip) return;
    strip.replaceChildren();
    byId("ds-colors").replaceChildren();
    const picked = new Set([...root.querySelectorAll('[name="role"]:checked')].map(el => el.value));
    byId("ds-all").checked = picked.size === 4;
    byId("ds-all").indeterminate = picked.size > 0 && picked.size < 4;
    const items = [
      ["surface", tok.surface.hex, tok.surface_565],
      ["text", tok.text.hex, tok.text_565],
      ["accent", tok.accent.hex, tok.accent_565],
      ["ok", tok.ok.hex, tok.ok_565],
    ];
    for (const [name, hex, c565] of items) {
      if (!picked.has(name)) continue;
      const row = byId("ds-colors").insertRow();
      const head = document.createElement("th");
      head.scope = "row";
      head.textContent = name;
      row.append(head);
      row.insertCell().textContent = hex;
      row.insertCell().textContent = c565;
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

  const byId = id => document.getElementById(id);
  const tabs = Array.from(root.querySelectorAll('[role="tab"]'));
  const dialog = byId("ds-dialog");
  const field = byId("ds-number");
  const motion = window.matchMedia("(prefers-reduced-motion: reduce)");
  const label = (en, bg) => state.locale === "bg" ? bg : en;
  const labels = {
    control: ["Control", "Управление"], settings: ["Settings", "Настройки"],
    "temperature-name": ["Target temperature", "Зададена температура"],
    "number-name": ["Set a target from 16 to 30 °C", "Въведете желаната температура от 16 до 30 °C"],
    "eco-name": ["Eco mode", "Енергоспестяващ режим"], "mode-name": ["Mode", "Режим"],
    heat: ["Heat", "Отопление"], cool: ["Cool", "Охлаждане"], auto: ["Auto", "Автоматичен"],
    save: ["Apply", "Приложи"], reset: ["Reset…", "Нулиране…"],
    prompt: ["Reset thermostat?", "Нулиране на термостата?"],
    warning: ["Restore 21 °C, auto mode and Eco off.", "Връщане към 21 °C, автоматичен режим без икономия."],
  };

  function showSource() {
    const data = result.data;
    const bindings = { web: data.web_css, desktop: data.desktop_slint, ...data.mobile,
      lvgl: data.embedded_lvgl, micro: data.micro_ch32v003 };
    const source = byId("ds-binding");
    source.textContent = bindings[byId("ds-source").value];
    source.style.whiteSpace = byId("ds-wrap").checked ? "pre-wrap" : "pre";
  }

  function showControls(key) {
    const web = byId("ds-web");
    web.dataset.dsTheme = state.theme;
    web.dataset.dsContrast = state.contrast;
    root.dataset.dsMotion = state.motion;
    web.lang = state.locale;
    for (const [id, pair] of Object.entries(labels)) byId("ds-" + id).textContent = label(...pair);
    byId("ds-motion").value = state.motion;
    for (const [name, on] of Object.entries({theme: state.theme === "light",
      contrast: state.contrast === "more", locale: state.locale === "bg"})) {
      root.querySelector('[data-action="' + name + '"]').setAttribute("aria-pressed", String(on));
    }
    const reset = state.screen === "reset";
    const active = reset ? state.notice || "control" : state.screen;
    for (const tab of tabs) {
      const selected = tab.dataset.key === active;
      tab.setAttribute("aria-selected", String(selected));
      tab.tabIndex = selected ? 0 : -1;
      byId(tab.getAttribute("aria-controls")).hidden = !selected;
    }
    byId("ds-temp").value = state.temp;
    byId("ds-temp").setAttribute("aria-valuetext", state.temp + " °C");
    byId("ds-reading").value = state.temp + " °C";
    byId("ds-eco").checked = state.eco;
    root.querySelector('[name="climate"][value="' + state.mode + '"]').checked = true;
    if (key || !field.value) {
      field.value = state.temp;
      field.removeAttribute("aria-invalid");
      byId("ds-error").textContent = "";
    }
    showReset(reset);
  }

  function showReset(reset) {
    dialog.querySelector('[data-key="cancel"]').textContent = label("Cancel", "Отказ");
    dialog.querySelector('[data-key="confirm"]').textContent = label("Confirm reset", "Потвърди");
    if (reset && !dialog.open) dialog.showModal();
    if (!reset && dialog.open) {
      dialog.close();
      byId("ds-reset").focus();
    }
    const status = state.notice === "reset" ? label("Reset complete", "Нулирането е готово") :
      state.notice === "cancel" ? label("Reset cancelled", "Отказано нулиране") : "";
    byId("ds-status").textContent = [status, state.temp + " °C", label(...labels[state.mode]),
      state.eco ? label("Eco on", "Икономия") : label("Eco off", "Без икономия")].filter(Boolean).join(" · ");
  }

  function renderAll(key = "") {
    if (!wasmReady) return;
    result = runPrplDesignEngine(key);
    const { data, steps, peak } = result;
    const { tokens, composite } = data;
    Object.assign(state, data.state, {temp: data.state.temp_c});
    const term = byId("ds-target-preview");
    renderAnsiToNode(term, data.tui);
    term.lang = state.locale;
    term.style.background = tokens.surface.hex;
    term.style.color = tokens.text.hex;
    byId("ds-term-title").textContent = `WASM VM · ${steps} steps · ${peak} B peak`;
    byId("ds-semantics-out").textContent = JSON.stringify({semantics: data.semantics, state: data.state}, null, 2);
    showControls(key);
    showSource();
    const swatch = byId("ds-contrast-swatch");
    swatch.style.background = tokens.surface.hex;
    swatch.style.color = tokens.text.hex;
    swatch.style.borderColor = tokens.accent.hex;
    swatch.textContent = `Text contrast ${tokens.text_ratio.toFixed(1)}:1 · Blend RGB565 0x${composite.rgb565.toString(16).padStart(4, "0")}`;
    byId("ds-contrast-out").textContent = `${composite.backend} · α = ${composite.alpha.toFixed(2)} · ${composite.unavailable}`;
    renderPaletteStrip(tokens);
    renderSpringSvg(data.spring);
    byId("ds-loading").hidden = true;
    root.setAttribute("aria-busy", "false");
  }

  function choose(action, value) {
    if (action === "play-spring") return playSpringPuck();
    if (action === "theme") state.theme = state.theme === "dark" ? "light" : "dark";
    if (action === "locale") state.locale = state.locale === "en" ? "bg" : "en";
    if (action === "contrast") state.contrast = state.contrast === "standard" ? "more" : "standard";
    if (action === "preset-spring") {
      state.k = value === "default" ? 700 : 800;
      state.zeta = value === "default" ? 90 : 60;
      byId("ds-k").value = state.k;
      byId("ds-zeta").value = state.zeta / 100;
    }
    renderAll();
  }

  root.addEventListener("click", ev => {
    const btn = ev.target.closest("button");
    if (btn?.dataset.key) renderAll(btn.dataset.key);
    if (btn?.dataset.action) choose(btn.dataset.action, btn.dataset.val);
  });

  dialog.addEventListener("cancel", ev => {
    ev.preventDefault();
    renderAll("cancel");
  });

  root.querySelector('[role="tablist"]').addEventListener("keydown", ev => {
    const i = tabs.indexOf(ev.target);
    const next = { ArrowRight: (i+1)%tabs.length, ArrowLeft: (i+tabs.length-1)%tabs.length,
      Home: 0, End: tabs.length-1 }[ev.key];
    if (next === undefined) return;
    ev.preventDefault();
    tabs[next].focus();
    tabs[next].click();
  });

  root.addEventListener("keydown", ev => {
    if (ev.altKey || ev.metaKey || ev.ctrlKey || dialog.open || /INPUT|TEXTAREA|SELECT/.test(ev.target.tagName)) return;
    const code = ev.key.toLowerCase();
    const key = {"+":"+", "=":"+", "-":"-", e:"eco", m:"mode"}[code];
    const action = {t:"theme", c:"contrast", l:"locale"}[code];
    if (key || action) {
      ev.preventDefault();
      if (key) renderAll(key);
      else choose(action);
    }
  });

  byId("ds-set").addEventListener("submit", ev => {
    ev.preventDefault();
    if (!field.validity.valid) {
      field.setAttribute("aria-invalid", "true");
      byId("ds-error").textContent = label("Enter a whole number from 16 to 30.", "Въведете цяло число от 16 до 30.");
      field.focus();
      return;
    }
    renderAll("set=" + field.valueAsNumber);
  });
  root.addEventListener("input", ({target}) => {
    if (target.id === "ds-all" || target.name === "role") {
      if (target.id === "ds-all") {
        for (const box of root.querySelectorAll('[name="role"]')) box.checked = target.checked;
      }
      return renderPaletteStrip(result.data.tokens);
    }
    if (target.name === "climate") return renderAll(target.value);
    switch (target.id) {
      case "ds-wrap": case "ds-source": return showSource();
      case "ds-temp": return renderAll("set=" + target.value);
      case "ds-eco": return renderAll("eco");
      case "ds-motion": state.motion = target.value; break;
      case "ds-k": state.k = Number(target.value); break;
      case "ds-zeta": state.zeta = Math.round(Number(target.value) * 100); break;
      case "ds-alpha": state.alpha = Math.round(Number(target.value) * 100); break;
      default: return;
    }
    renderAll();
    if (target.id === "ds-motion") playSpringPuck();
  });
  motion.addEventListener("change", () => {
    if (!motion.matches || state.motion !== "full") return;
    state.motion = "reduced";
    renderAll();
    if (result) playSpringPuck();
  });

  const tip = byId("ds-tip");
  const help = tip.parentElement;
  for (const event of ["focusin", "mouseenter"]) help.addEventListener(event, () => {tip.hidden = false;});
  for (const event of ["focusout", "mouseleave"]) help.addEventListener(event, () => {
    if (!help.matches(":hover, :focus-within")) tip.hidden = true;
  });
  const jump = byId("ds-jump");
  const menu = byId("ds-menu");
  const links = Array.from(menu.children);
  function openMenu(on, index = 0) {
    menu.hidden = !on;
    jump.setAttribute("aria-expanded", String(on));
    if (on) links[index].focus();
  }
  jump.onclick = () => openMenu(menu.hidden);
  jump.onkeydown = ev => {
    if (!["ArrowDown", "ArrowUp"].includes(ev.key)) return;
    ev.preventDefault();
    openMenu(true, ev.key === "ArrowDown" ? 0 : links.length - 1);
  };
  menu.onkeydown = ev => {
    const i = links.indexOf(ev.target);
    const next = {ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: links.length - 1}[ev.key];
    if (next === undefined) return;
    ev.preventDefault();
    links[(next + links.length) % links.length].focus();
  };
  document.addEventListener("keydown", ev => {
    if (ev.key !== "Escape") return;
    tip.hidden = true;
    if (!menu.hidden) { openMenu(false); jump.focus(); }
  });
  menu.onclick = () => openMenu(false);
  for (const event of ["focusin", "pointerdown"]) document.addEventListener(event, ev => {
    if (!menu.hidden && !jump.parentElement.contains(ev.target)) openMenu(false);
  });

  bootPrplWasm().then(() => { renderAll(); playSpringPuck(); }).catch(err => {
    byId("ds-loading").hidden = true;
    byId("ds-target-preview").textContent = "Could not start the controller. " + err;
    root.setAttribute("aria-busy", "false");
  });
}
