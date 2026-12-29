// Split-pane resizing, lesson back-link, and Problems/Outline/Files/Tabs rendering.
import { messages } from "./messages.js";
import { clearNode } from "./telemetry.js";
import { lspRangeToMonaco } from "./monaco-lsp.js";

export function resizePane(handle, $) {
  const pane = handle.getAttribute("aria-controls");
  const vertical = pane !== "bottom";
  const axis = vertical ? "clientX" : "clientY";
  const prop = "--" + pane + (vertical ? "-width" : "-height");
  const direction = pane === "side" ? 1 : -1;
  const layout = $("#layout");
  const parent = handle.parentElement;
  const min = pane === "docs" ? 240 : 168;
  let value;
  let drag;
  let custom = false;

  function apply(next) {
    const available = parent.getBoundingClientRect()[vertical ? "width" : "height"];
    const limit = vertical
      ? available * (pane === "docs" ? 0.39 : 0.27)
      : Math.min(available * 0.55, available - $("#tabs").offsetHeight - 166);
    const max = Math.max(min, Math.floor(limit));
    value = Math.max(min, Math.min(max, Math.round(next)));
    layout.style.setProperty(prop, value + "px");
    for (const [name, number] of [["min", min], ["max", max], ["now", value]]) {
      handle.setAttribute("aria-value" + name, number);
    }
    handle.setAttribute("aria-valuetext", value + " pixels");
  }

  const defaults = () => (vertical ? (pane === "docs" ? 352 : 208) : parent.clientHeight * 0.34);
  const fit = () => {
    if (handle.offsetWidth) apply(custom ? value : defaults());
  };
  new ResizeObserver(fit).observe(parent);
  fit();
  handle.ondblclick = () => {
    custom = false;
    apply(defaults());
  };
  handle.onpointerdown = (event) => {
    if (event.button !== 0 || !event.isPrimary) return;
    handle.setPointerCapture(event.pointerId);
    drag = { start: event[axis], size: value, id: event.pointerId };
  };
  handle.onpointermove = (event) => {
    if (drag?.id !== event.pointerId) return;
    custom = true;
    apply(drag.size + (event[axis] - drag.start) * direction);
  };
  handle.onlostpointercapture = () => {
    drag = null;
  };
  handle.onkeydown = (event) => {
    const keys = vertical ? { ArrowLeft: -1, ArrowRight: 1 } : { ArrowUp: -1, ArrowDown: 1 };
    if (event.key === "Home") apply(min);
    else if (event.key === "End") apply(Infinity);
    else if (keys[event.key]) apply(value + direction * keys[event.key] * 16);
    else return;
    custom = true;
    event.preventDefault();
  };
}

export function lessonLink($) {
  if (!document.referrer) return;
  const ref = new URL(document.referrer);
  const root = new URL("../", location.href);
  if (ref.origin !== root.origin || !ref.pathname.startsWith(root.pathname)) return;
  if (ref.pathname.startsWith(root.pathname + "ide/")) return;
  let saved;
  try {
    saved = sessionStorage.getItem("prpl.lesson");
  } catch {
    /* Fall back to the referring page. */
  }
  if (saved?.startsWith(ref.href + "#")) ref.hash = saved.slice(ref.href.length);
  const back = $("#lesson-return");
  back.href = ref.href;
  back.textContent = messages.backToLesson;
  back.classList.add("return");
}

export function updateStatusBar(state, $) {
  const engineEl = $("#status-engine");
  const levelEl = $("#status-level");
  const fileEl = $("#status-file");
  const mode = $("#engine")?.value || "vm";
  if (engineEl) {
    engineEl.textContent =
      mode === "jit"
        ? messages.statusEngineJit
        : mode === "native"
          ? messages.statusEngineNative
          : messages.statusEngineVm;
    engineEl.className = `status-item ${mode}`;
  }
  if (levelEl) {
    levelEl.textContent = messages.statusLevel($("#level")?.value || 2);
  }
  if (fileEl) {
    fileEl.textContent = state.activeFile || "";
    fileEl.title = state.activeFile || "";
  }
}

export function renderProblemsView(state, $, fileUri) {
  const ul = $("#problems");
  clearNode(ul);
  const uri = state.activeFile ? fileUri(state.activeFile) : null;
  const diags = (uri && state.diagnostics.get(uri)) || [];
  $("#problem-count").textContent = String(diags.length);
  if (!diags.length) {
    const li = document.createElement("li");
    li.className = "ok";
    li.textContent = messages.noProblems;
    ul.appendChild(li);
    return;
  }
  const frag = document.createDocumentFragment();
  for (const d of diags) {
    const li = document.createElement("li");
    const line = (d.range?.start?.line ?? 0) + 1;
    li.className = d.severity === 2 ? "warn" : "err";
    const codeEl = document.createElement("b");
    codeEl.textContent = String(d.code || "ERR");
    const msgEl = document.createElement("span");
    msgEl.textContent = `line ${line}: ${String(d.message || "")}`;
    li.appendChild(codeEl);
    li.appendChild(msgEl);
    li.onclick = () => {
      state.editor.revealLineInCenter(line);
      if (d.range) state.editor.setSelection(lspRangeToMonaco(state.monaco, d.range));
      else state.editor.setPosition({ lineNumber: line, column: 1 });
      state.editor.focus();
    };
    frag.appendChild(li);
  }
  ul.appendChild(frag);
}

export function renderOutlineView(state, $, fileUri) {
  const ul = $("#outline");
  clearNode(ul);
  if (!state.activeFile || !state.activeFile.endsWith(".prpl") || !state.lsp) return;
  const syms =
    state.lsp.request("textDocument/documentSymbol", {
      textDocument: { uri: fileUri(state.activeFile) },
    }) || [];
  const frag = document.createDocumentFragment();
  for (const s of syms) {
    const li = document.createElement("li");
    const line = ((s.location ? s.location.range : s.range)?.start?.line ?? 0) + 1;
    const tag = { 5: "type", 10: "enum", 12: "fn", 13: "let" }[s.kind] || "sym";
    const tagEl = document.createElement("i");
    tagEl.textContent = tag;
    li.appendChild(tagEl);
    li.appendChild(document.createTextNode(String(s.name || "")));
    li.onclick = () => {
      state.editor.revealLineInCenter(line);
      state.editor.setPosition({ lineNumber: line, column: 1 });
      state.editor.focus();
    };
    frag.appendChild(li);
  }
  ul.appendChild(frag);
}

export function renderFileTreeView(state, $, selectFile) {
  const ul = $("#files");
  clearNode(ul);
  const frag = document.createDocumentFragment();
  for (const name of Object.keys(state.files).sort()) {
    const li = document.createElement("li");
    li.className = name === state.activeFile ? "file on" : "file";
    li.appendChild(document.createTextNode(name));
    if (state.generatedFiles.has(name)) {
      const badge = document.createElement("span");
      badge.className = "badge";
      badge.textContent = "out";
      li.appendChild(badge);
    }
    li.setAttribute("role", "button");
    li.tabIndex = 0;
    li.onclick = () => selectFile(name);
    li.onkeydown = (event) => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        selectFile(name);
      }
    };
    frag.appendChild(li);
  }
  ul.appendChild(frag);
}

export function renderTabsView(state, $, openFile, renderTabs) {
  const bar = $("#tabs");
  clearNode(bar);
  const frag = document.createDocumentFragment();
  for (const name of state.openTabs) {
    const div = document.createElement("div");
    div.className = name === state.activeFile ? "tab on" : "tab";
    const lbl = document.createElement("span");
    lbl.textContent = name;
    div.appendChild(lbl);
    if (state.openTabs.length > 1) {
      const closeBtn = document.createElement("span");
      closeBtn.className = "tab-close";
      closeBtn.textContent = "×";
      closeBtn.title = messages.closeFile(name);
      closeBtn.onclick = (ev) => {
        ev.stopPropagation();
        state.openTabs = state.openTabs.filter((t) => t !== name);
        if (state.activeFile === name) openFile(state.openTabs[state.openTabs.length - 1]);
        else renderTabs();
      };
      div.appendChild(closeBtn);
    }
    div.onclick = () => openFile(name);
    frag.appendChild(div);
  }
  bar.appendChild(frag);
}
