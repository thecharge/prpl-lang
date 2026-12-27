// PRPL Browser IDE controller: Monaco Editor + Real Rust WASM LSP + Tier-0 VM + Browser WASM-JIT
import { createCommandRunner, runTarget } from "./commands.js";
import { appendOutput, clearNode } from "./telemetry.js";
import { loadMonaco, lspRangeToMonaco, registerMonacoLspProviders } from "./monaco-lsp.js";
import { messages } from "./messages.js";
import {
  WasmLspClient,
  initPrplWasm,
  runInWorker,
  runPrplTool,
  runPrplVm,
  runPrplWasmJit,
  stopPrplWorker,
} from "./wasm-bridge.js";

const $ = (sel) => document.querySelector(sel);
const $$ = (sel) => Array.from(document.querySelectorAll(sel));

const state = {
  monaco: null,
  editor: null,
  lsp: null,
  projects: [],
  drafts: new Map(),
  revision: 0,
  docs: {},
  currentProject: null,
  files: {},
  generatedFiles: new Set(),
  openTabs: [],
  activeFile: null,
  models: new Map(),
  diagnostics: new Map(),
  pendingChanges: new Map(),
  nativeApi: false,
};

async function postNativeApi(endpoint, payload) {
  const resp = await fetch(endpoint, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  if (!resp.ok) {
    throw new Error(messages.nativeRequestFailed(endpoint, resp.status));
  }
  return resp.json();
}

function fileUri(name) {
  return `file:///workspace/${name}`;
}

function fileLanguage(name) {
  if (name.endsWith(".prpl")) return "prpl";
  if (name.endsWith(".json")) return "json";
  if (name.endsWith(".toml")) return "ini";
  if (name.endsWith(".md")) return "markdown";
  return "plaintext";
}

function setPill(id, text, cls) {
  const el = $(id);
  el.textContent = text;
  el.className = `pill ${cls}`;
}

let astRequest = 0;
async function refreshAst() {
  const request = ++astRequest;
  const model = state.editor?.getModel();
  const file = state.activeFile;
  if (!$("#panel-ast").classList.contains("on")) return;
  if (!model || !file?.endsWith(".prpl")) {
    $("#ast").textContent = "";
    return;
  }
  const version = model.getVersionId();
  const source = model.getValue();
  const level = Number($("#level").value || 2);
  let output;
  try {
    if ($("#engine").value === "native" && state.nativeApi) {
      const result = await postNativeApi("/api/tool", { tool: "ast", source, file_name: file, level, files: state.files });
      output = [result.stdout, result.stderr].filter(Boolean).join("\n");
    } else {
      const result = await runInWorker("tool", { cmd: "ast", source, options: { fileName: file, level, files: state.files } });
      output = result.output;
    }
  } catch (error) {
    output = String(error);
  }
  if (request === astRequest && model === state.editor.getModel() && version === model.getVersionId()) {
    $("#ast").textContent = output;
  }
}

function showPanel(name) {
  $$("#bottom .ptabs button").forEach((b) => b.classList.toggle("on", b.dataset.panel === name));
  $$("#bottom .panel").forEach((p) => p.classList.toggle("on", p.id === `panel-${name}`));
  if (name === "ast") return refreshAst();
}

function isTestSnippet(snippet) {
  return /(?:^|\n)\s*test\s+`/.test(snippet);
}

function inferSnippetLevel(snippet, explicitLevel) {
  if (explicitLevel) return explicitLevel;
  if (/@gpu|std\/gpu|@requires|@ensures|\bprove\b|\bstage\s+/.test(snippet)) return 3;
  return null;
}

function openSnippet(snippet, explicitLevel) {
  const level = inferSnippetLevel(snippet, explicitLevel);
  if (!state.currentProject) loadProject("examples");
  if (level) {
    // Keep an open project's edited files when opening a lesson from embedded help.
    const fixtures = state.projects.find(p => p.id === "examples")?.files || {};
    for (const [name, data] of Object.entries(fixtures)) {
      if (name.startsWith("data/") && snippet.includes("`" + name + "`")) state.files[name] ??= data;
    }
    configureProjectSpelling();
    $("#tier").value = "";
    $("#engine").value = "vm";
    $("#engine").dispatchEvent(new Event("change"));
  }
  state.files["scratch.prpl"] = snippet;
  state.revision++;
  const existing = state.models.get(fileUri("scratch.prpl"));
  if (existing) existing.setValue(snippet);
  openFile("scratch.prpl");
  if (level) {
    $("#level").value = String(level);
    $("#level").dispatchEvent(new Event("change"));
  }
  runCommand(isTestSnippet(snippet) ? "test" : "run");
}

function sanitizeDomTree(root) {
  const blockedTags = new Set(["SCRIPT", "IFRAME", "OBJECT", "EMBED", "FORM", "STYLE", "LINK", "META"]);
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
  const toRemove = [];
  let node = walker.nextNode();
  while (node) {
    if (blockedTags.has(node.tagName)) {
      toRemove.push(node);
    } else {
      for (const attr of Array.from(node.attributes)) {
        const lname = attr.name.toLowerCase();
        const val = attr.value.trim().toLowerCase();
        if (lname.startsWith("on")) {
          node.removeAttribute(attr.name);
        } else if (
          (lname === "href" || lname === "src" || lname === "xlink:href") &&
          (val.startsWith("javascript:") || val.startsWith("data:") || val.startsWith("vbscript:"))
        ) {
          node.removeAttribute(attr.name);
        }
      }
    }
    node = walker.nextNode();
  }
  for (const el of toRemove) el.remove();
}

function handleLspNotification(method, params) {
  if (method !== "textDocument/publishDiagnostics" || !params) return;
  const uri = params.uri;
  const diags = params.diagnostics || [];
  state.diagnostics.set(uri, diags);
  const model = state.models.get(uri);
  if (model && state.monaco) {
    const markers = diags.map((d) => ({
      severity:
        d.severity === 2
          ? state.monaco.MarkerSeverity.Warning
          : state.monaco.MarkerSeverity.Error,
      code: d.code || "",
      message: d.message || "",
      startLineNumber: (d.range?.start?.line ?? 0) + 1,
      startColumn: (d.range?.start?.character ?? 0) + 1,
      endLineNumber: (d.range?.end?.line ?? 0) + 1,
      endColumn: (d.range?.end?.character ?? 80) + 1,
      source: "prpl",
    }));
    state.monaco.editor.setModelMarkers(model, "prpl", markers);
  }
  renderProblems();
}

function renderProblems() {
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
    ul.appendChild(li);
  }
}

function renderOutline() {
  const ul = $("#outline");
  clearNode(ul);
  if (!state.activeFile || !state.activeFile.endsWith(".prpl") || !state.lsp) return;
  const syms =
    state.lsp.request("textDocument/documentSymbol", {
      textDocument: { uri: fileUri(state.activeFile) },
    }) || [];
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
    ul.appendChild(li);
  }
}

function renderFileTree() {
  const ul = $("#files");
  clearNode(ul);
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
    li.onkeydown = event => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        selectFile(name);
      }
    };
    ul.appendChild(li);
  }
}

function renderTabs() {
  const bar = $("#tabs");
  clearNode(bar);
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
      closeBtn.title = `Close ${name}`;
      closeBtn.onclick = (ev) => {
        ev.stopPropagation();
        state.openTabs = state.openTabs.filter((t) => t !== name);
        if (state.activeFile === name) {
          openFile(state.openTabs[state.openTabs.length - 1]);
        } else {
          renderTabs();
        }
      };
      div.appendChild(closeBtn);
    }
    div.onclick = () => openFile(name);
    bar.appendChild(div);
  }
}

function ensureModel(name) {
  const uriStr = fileUri(name);
  if (state.models.has(uriStr)) return state.models.get(uriStr);
  const uri = state.monaco.Uri.parse(uriStr);
  const existing = state.monaco.editor.getModel(uri);
  const model =
    existing ||
    state.monaco.editor.createModel(state.files[name] || "", fileLanguage(name), uri);
  let timer;
  function flush() {
    clearTimeout(timer);
    state.pendingChanges.delete(model);
    state.lsp.didChange(uriStr, model.getValue());
    if (model === state.editor.getModel()) refreshAst();
    renderOutline();
  }
  model.onWillDispose(() => {
    clearTimeout(timer);
    state.pendingChanges.delete(model);
  });
  model.onDidChangeContent(() => {
    const text = model.getValue();
    state.files[name] = text;
    state.revision++;
    if (name.endsWith(".prpl") && state.lsp) {
      clearTimeout(timer);
      state.pendingChanges.set(model, flush);
      timer = setTimeout(flush, 120);
    } else if (state.lsp) {
      clearTimeout(timer);
      timer = setTimeout(configureProjectSpelling, 120);
    }
  });
  state.models.set(uriStr, model);
  if (name.endsWith(".prpl") && state.lsp) {
    state.lsp.didOpen(uriStr, state.files[name] || "");
  }
  return model;
}

function configureProjectSpelling() {
  const files = Object.fromEntries(Object.entries(state.files)
    .filter(([name]) => !name.endsWith(".prpl"))
    .map(([name, text]) => [fileUri(name), text]));
  state.lsp?.notify("workspace/didChangeConfiguration", { settings: { projectFiles: files } });
}

function configureRunTarget(name) {
  const levels = state.currentProject?.file_levels;
  if (levels && (levels[name] || levels[state.activeFile])) {
    const level = levels[name] || state.currentProject.default_level;
    $("#level").value = String(level);
    state.lsp?.setLevel(level);
  }
  const target = runTarget(state.currentProject, name);
  if (!state.nativeApi && target !== runTarget(state.currentProject, state.activeFile || "")) {
    $("#args").value = target?.args ?? state.currentProject.default_args ?? "";
  }
  const run = $('#toolbar button[data-cmd="run"]');
  run.title = target && !state.nativeApi ? messages.runEntry(target.entry) : messages.runFile;
  run.textContent = target && !state.nativeApi ? messages.runProject : messages.run;
}

function drawer(open) {
  document.body.classList.toggle("side-open", open);
  $("#toggle-side").setAttribute("aria-expanded", String(open));
}

function selectFile(name) {
  openFile(name);
  if (document.body.classList.contains("side-open")) {
    drawer(false);
    state.editor.focus();
  }
}

function openFile(name) {
  if (!(name in state.files)) return;
  if (!state.openTabs.includes(name)) state.openTabs.push(name);
  configureRunTarget(name);
  state.activeFile = name;
  const model = ensureModel(name);
  state.editor.setModel(model);
  refreshAst();
  if (name.endsWith(".prpl") && state.lsp) {
    state.lsp.didChange(fileUri(name), model.getValue());
  }
  renderFileTree();
  renderTabs();
  renderProblems();
  renderOutline();
}

function renderProjectList() {
  const ul = $("#project-list");
  if (!ul) return;
  clearNode(ul);
  for (const p of state.projects) {
    const li = document.createElement("li");
    const count = Object.keys(p.files || {}).length;
    const isActive = state.currentProject && state.currentProject.id === p.id;
    li.className = isActive ? "on" : "";
    li.title = `${p.name} (${count} files)`;
    const label = document.createElement("span");
    label.className = "proj-name";
    label.textContent = p.name;
    const badge = document.createElement("span");
    badge.className = "proj-count";
    badge.textContent = String(count);
    li.appendChild(label);
    li.appendChild(badge);
    li.onclick = () => {
      const sel = $("#project");
      if (sel) sel.value = p.id;
      loadProject(p.id);
    };
    ul.appendChild(li);
  }
}

function closeProjectModels() {
  for (const [uriStr, model] of state.models.entries()) {
    if (state.lsp && uriStr.endsWith(".prpl")) {
      state.lsp.didClose(uriStr);
    }
    model.dispose();
  }
  state.models.clear();
  state.diagnostics.clear();
}

// Keep the entry file interactive while Monaco and the language server index
// the remaining files. A new project always owns a new files object.
function indexProjectFiles(files) {
  const sources = Object.keys(files).filter(name => name.endsWith(".prpl"));
  let next = 0;
  function step() {
    if (files !== state.files) return;
    const start = performance.now();
    while (next < sources.length) {
      ensureModel(sources[next++]);
      if (performance.now() - start >= 8) break;
    }
    if (next < sources.length) setTimeout(step, 0);
  }
  setTimeout(step, 0);
}

function loadProject(projId) {
  const proj = state.projects.find((p) => p.id === projId) || state.projects[0];
  if (!proj) return;
  if (state.currentProject) {
    state.drafts.set(state.currentProject.id, { files: state.files, generated: state.generatedFiles });
  }
  const draft = state.drafts.get(proj.id);
  state.currentProject = proj;
  state.activeFile = "";
  const sel = $("#project");
  if (sel && sel.value !== proj.id) sel.value = proj.id;
  renderProjectList();
  state.files = { ...(draft?.files ?? proj.files) };
  state.generatedFiles = new Set(draft?.generated);
  state.revision++;
  state.openTabs = [];
  closeProjectModels();
  $("#args").value = proj.default_args || "";
  $("#tier").value = "";
  $("#fail-stage").value = "";
  $("#level").value = String(proj.default_level || 2);
  if (state.lsp) state.lsp.setLevel(proj.default_level || 2);
  configureProjectSpelling();
  if (!state.nativeApi && proj.default_engine === "wasm_jit") {
    $("#engine").value = "jit";
    setPill("#wasm-status", "WASM-JIT Active", "jit");
  } else if (!state.nativeApi) {
    $("#engine").value = "vm";
    setPill("#wasm-status", "Rust WASM Ready", "on");
  }
  updateCompilerOptions();
  openFile(proj.default_file || Object.keys(state.files)[0]);
  indexProjectFiles(state.files);
  appendOutput(
    `$ loaded project: ${proj.name}`,
    messages.projectOpened(state.activeFile),
    "dim",
  );
}

const runCommand = createCommandRunner({state, fileUri, postNativeApi, renderFileTree, showPanel});

async function renderDocTab(tab) {
  $$("#docs .ptabs button").forEach((b) => b.classList.toggle("on", b.dataset.doc === tab));
  const view = $("#doc-view");
  clearNode(view);
  const raw = state.docs[tab] || "";
  if (tab === "llms") {
    const pre = document.createElement("pre");
    const code = document.createElement("code");
    code.textContent = raw;
    pre.appendChild(code);
    view.appendChild(pre);
    return;
  }
  if (window.marked) {
    const parsedHtml = window.marked.parse(raw);
    const doc = new DOMParser().parseFromString(parsedHtml, "text/html");
    sanitizeDomTree(doc.body);
    for (const heading of doc.querySelectorAll("h1")) {
      const section = document.createElement("h2");
      section.textContent = heading.textContent;
      heading.replaceWith(section);
    }
    while (doc.body.firstChild) view.appendChild(doc.body.firstChild);
  } else {
    const pre = document.createElement("pre");
    pre.textContent = raw;
    view.appendChild(pre);
  }
  for (const table of view.querySelectorAll("table")) {
    if (table.parentElement.classList.contains("table-scroll")) continue;
    const region = document.createElement("div");
    region.className = "table-scroll";
    region.tabIndex = 0;
    region.setAttribute("role", "region");
    region.setAttribute("aria-label", messages.scrollTable);
    table.replaceWith(region);
    region.append(table);
  }
  for (const pre of view.querySelectorAll("pre")) pre.tabIndex = 0;
  // Open the selected PRPL example in the editor.
  view.querySelectorAll("pre > code.language-prpl").forEach((codeEl) => {
    const pre = codeEl.parentElement;
    const btn = document.createElement("button");
    btn.className = "try-btn";
    btn.textContent = messages.tryInEditor;
    btn.onclick = () => {
      const snippet = codeEl.textContent || "";
      openSnippet(snippet, tab === "syntax" ? (isTestSnippet(snippet) ? 2 : 1) : null);
    };
    pre.appendChild(btn);
  });
  // Render mermaid diagrams with strict security level
  if (window.mermaid) {
    const blocks = view.querySelectorAll("pre > code.language-mermaid");
    for (const codeEl of blocks) {
      const div = document.createElement("div");
      div.className = "mermaid";
      div.textContent = codeEl.textContent || "";
      codeEl.parentElement.replaceWith(div);
    }
    try {
      await window.mermaid.run({ nodes: view.querySelectorAll(".mermaid") });
    } catch (_) {
      // keep raw diagram if mermaid encounters syntax edge case
    }
  }
}

function applyUrlHash() {
  const hash = (window.location.hash || "").replace(/^#/, "");
  if (!hash) return false;
  const params = new URLSearchParams(hash);
  const exampleId = params.get("example") || params.get("project");
  if (exampleId && state.projects.some((p) => p.id === exampleId)) {
    $("#project").value = exampleId;
    loadProject(exampleId);
    runCommand("run");
    return true;
  }
  const encoded = params.get("code");
  if (encoded) {
    try {
      const normalized = encoded.replaceAll("-", "+").replaceAll("_", "/");
      const bin = atob(normalized);
      const bytes = Uint8Array.from(bin, (c) => c.charCodeAt(0));
      const snippet = new TextDecoder().decode(bytes);
      const level = Number(params.get("level"));
      openSnippet(snippet, [1, 2, 3].includes(level) ? level : null);
      return true;
    } catch (_) {
      // ignore malformed code hash
    }
  }
  return false;
}

function updateCompilerOptions() {
  const mode = $("#engine").value;
  $("#optimize").disabled = mode !== "jit";
  $("#tree-shake").disabled = mode === "native";
}

function resizePane(handle) {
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
    const limit = vertical ? available * (pane === "docs" ? 0.39 : 0.27)
      : Math.min(available * 0.55, available - $("#tabs").offsetHeight - 166);
    const max = Math.max(min, Math.floor(limit));
    value = Math.max(min, Math.min(max, Math.round(next)));
    layout.style.setProperty(prop, value + "px");
    for (const [name, number] of [["min", min], ["max", max], ["now", value]]) {
      handle.setAttribute("aria-value" + name, number);
    }
    handle.setAttribute("aria-valuetext", value + " pixels");
  }

  const defaults = () => vertical ? (pane === "docs" ? 352 : 208) : parent.clientHeight * 0.34;
  const fit = () => { if (handle.offsetWidth) apply(custom ? value : defaults()); };
  new ResizeObserver(fit).observe(parent);
  fit();
  handle.ondblclick = () => { custom = false; apply(defaults()); };
  handle.onpointerdown = event => {
    if (event.button !== 0 || !event.isPrimary) return;
    handle.setPointerCapture(event.pointerId);
    drag = { start: event[axis], size: value, id: event.pointerId };
  };
  handle.onpointermove = event => {
    if (drag?.id !== event.pointerId) return;
    custom = true;
    apply(drag.size + (event[axis] - drag.start) * direction);
  };
  handle.onlostpointercapture = () => { drag = null; };
  handle.onkeydown = event => {
    const keys = vertical ? {ArrowLeft:-1, ArrowRight:1} : {ArrowUp:-1, ArrowDown:1};
    if (event.key === "Home") apply(min);
    else if (event.key === "End") apply(Infinity);
    else if (keys[event.key]) apply(value + direction * keys[event.key] * 16);
    else return;
    custom = true;
    event.preventDefault();
  };
}

function lessonLink() {
  if (!document.referrer) return;
  const ref = new URL(document.referrer);
  const root = new URL("../", location.href);
  if (ref.origin !== root.origin || !ref.pathname.startsWith(root.pathname)) return;
  if (ref.pathname.startsWith(root.pathname + "ide/")) return;
  let saved;
  try { saved = sessionStorage.getItem("prpl.lesson"); } catch { /* Fall back to the referring page. */ }
  if (saved?.startsWith(ref.href + "#")) ref.hash = saved.slice(ref.href.length);
  const back = $("#lesson-return");
  back.href = ref.href;
  back.textContent = "← Back to lesson";
  back.classList.add("return");
}

async function boot() {
  lessonLink();
  try {
    const [monaco, projectsResp, docsResp, runtimeCfg] = await Promise.all([
      loadMonaco(),
      fetch("./projects.json").then((r) => r.json()),
      fetch("./docs_data.json").then((r) => r.json()),
      fetch("./runtime-config.json")
        .then((r) => (r.ok ? r.json() : { nativeApi: false }))
        .catch(() => ({ nativeApi: false })),
      initPrplWasm(),
    ]);
    state.monaco = monaco;
    state.projects = projectsResp;
    state.docs = docsResp;
    state.nativeApi = Boolean(runtimeCfg && runtimeCfg.nativeApi);

    window.registerPrpl(monaco);
    monaco.editor.defineTheme("sndv-dark", {
      base: "vs-dark",
      inherit: true,
      rules: [
        { token: "keyword", foreground: "f8bb5c", fontStyle: "bold" },
        { token: "keyword.contextual", foreground: "f8bb5c" },
        { token: "string", foreground: "8caeaf" },
        { token: "string.escape", foreground: "97c4cf" },
        { token: "string.interp", foreground: "cf8e72" },
        { token: "type", foreground: "97c4cf" },
        { token: "type.identifier", foreground: "97c4cf" },
        { token: "type.unit", foreground: "97c4cf", fontStyle: "italic" },
        { token: "predefined", foreground: "97c4cf" },
        { token: "annotation", foreground: "a79bc8" },
        { token: "comment", foreground: "b9babb", fontStyle: "italic" },
        { token: "comment.doc", foreground: "8caeaf" },
        { token: "number", foreground: "cf8e72" },
        { token: "number.hex", foreground: "cf8e72" },
        { token: "operator", foreground: "d3d6d5" },
        { token: "delimiter", foreground: "b9babb" },
        { token: "identifier", foreground: "f3f5f6" },
      ],
      colors: {
        "editor.background": "#242424",
        "editor.foreground": "#f3f5f6",
        "editor.selectionBackground": "#3d3d3d",
        "editor.inactiveSelectionBackground": "#333333",
        "editor.lineHighlightBackground": "#303337",
        "editor.lineHighlightBorder": "#303337",
        "editorLineNumber.foreground": "#666666",
        "editorLineNumber.activeForeground": "#d3d6d5",
        "editorCursor.foreground": "#f8bb5c",
        "editorGutter.background": "#242424",
        "editorIndentGuide.background": "#333333",
        "editorIndentGuide.activeBackground": "#666666",
        "editorWidget.background": "#303337",
        "editorWidget.border": "#666666",
        "editorSuggestWidget.background": "#303337",
        "editorSuggestWidget.border": "#666666",
        "editorSuggestWidget.foreground": "#f3f5f6",
        "editorSuggestWidget.selectedBackground": "#3d3d3d",
        "editorSuggestWidget.highlightForeground": "#f8bb5c",
        "editorHoverWidget.background": "#303337",
        "editorHoverWidget.border": "#666666",
        "scrollbarSlider.background": "#66666655",
        "scrollbarSlider.hoverBackground": "#66666688",
        "scrollbarSlider.activeBackground": "#f8bb5c88",
      },
    });
    registerMonacoLspProviders(monaco, state, openFile, fileUri);

    state.lsp = new WasmLspClient(docsResp.kb_json, 2, handleLspNotification);
    if (state.nativeApi) {
      const engSelect = $("#engine");
      const opt = document.createElement("option");
      opt.value = "native";
      opt.textContent = messages.nativeRuntime;
      engSelect.insertBefore(opt, engSelect.firstChild);
      engSelect.value = "native";
      setPill("#wasm-status", "Native prpl Ready", "on");
    } else {
      setPill("#wasm-status", "Rust WASM Ready", "on");
    }
    setPill("#lsp-status", "LSP Ready", "on");

    state.editor = monaco.editor.create($("#editor"), {
      theme: "sndv-dark",
      automaticLayout: true,
      fixedOverflowWidgets: true,
      minimap: { enabled: false },
      fontFamily: '"JetBrains Mono", "JetBrains Mono Variable", ui-monospace, "SFMono-Regular", Menlo, monospace',
      fontSize: 13.5,
      tabSize: 4,
      insertSpaces: true,
      scrollBeyondLastLine: false,
      quickSuggestions: { other: true, comments: false, strings: false },
      quickSuggestionsDelay: 40,
      suggestOnTriggerCharacters: true,
      wordBasedSuggestions: "off",
      acceptSuggestionOnEnter: "on",
    });
    state.editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter, () => runCommand("run"));
    $$("#layout [role=separator][aria-controls]").forEach(resizePane);
    const toggleDocsBtn = $("#toggle-docs");
    if (toggleDocsBtn) {
      toggleDocsBtn.onclick = () => {
        $("#layout").classList.toggle("docs-hidden");
        state.editor.layout();
      };
    }
    const shareBtn = $("#share-btn");
    if (shareBtn) {
      shareBtn.onclick = async () => {
        const src = state.files[state.activeFile] || "";
        const bytes = new TextEncoder().encode(src);
        let bin = "";
        bytes.forEach((b) => { bin += String.fromCharCode(b); });
        const b64 = btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
        const hash = `#code=${b64}&level=${$("#level").value}`;
        const url = `${window.location.origin}${window.location.pathname}${hash}`;
        window.history.replaceState(null, "", hash);
        try {
          await navigator.clipboard.writeText(url);
          appendOutput("$ share", `Copied shareable URL (${url.length} chars) to clipboard.`, "ok");
        } catch (_) {
          appendOutput("$ share", `Updated address bar hash: ${url}`, "ok");
        }
      };
    }
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") {
        if (document.body.classList.contains("side-open")) {
          drawer(false);
          $("#toggle-side").focus();
        }
        const mt = $("#more-tools");
        if (mt && mt.open) mt.open = false;
      }
    });
    document.addEventListener("click", (ev) => {
      const mt = $("#more-tools");
      if (mt && mt.open && !mt.contains(ev.target)) {
        mt.open = false;
      }
    });

    const projSelect = $("#project");
    for (const p of state.projects) {
      const opt = document.createElement("option");
      opt.value = p.id;
      opt.textContent = p.name;
      projSelect.appendChild(opt);
    }
    projSelect.onchange = () => loadProject(projSelect.value);
    renderProjectList();

    $("#engine").onchange = () => {
      const mode = $("#engine").value;
      updateCompilerOptions();
      if (mode === "native") {
        setPill("#wasm-status", "Native prpl Ready", "on");
      } else if (mode === "jit") {
        setPill("#wasm-status", "WASM-JIT Active", "jit");
      } else {
        setPill("#wasm-status", "Rust WASM Ready", "on");
      }
    };
    $("#level").onchange = () => {
      if (state.lsp) state.lsp.setLevel(Number($("#level").value));
      renderProblems();
    };
    $("#new-file").onclick = () => {
      const name = window.prompt("New virtual file name (e.g. demo.prpl or data.csv):", "demo.prpl");
      if (!name || !name.trim()) return;
      const clean = name.trim();
      if (!(clean in state.files)) {
        state.files[clean] = "";
        state.revision++;
      }
      selectFile(clean);
    };

    $$("#toolbar button[data-cmd]").forEach((btn) => {
      btn.addEventListener("mousedown", event => {
        if (event.button === 0 && state.editor?.hasTextFocus()) event.preventDefault();
      });
      btn.onclick = () =>
        runCommand(btn.dataset.cmd, { coverage: btn.dataset.coverage === "1" });
    });
    const stopBtn = $("#stop-btn");
    if (stopBtn) {
      stopBtn.onclick = () => stopPrplWorker("Execution stopped by user.");
    }
    const sideBtn = $("#toggle-side");
    if (sideBtn) {
      sideBtn.onclick = () => drawer(!document.body.classList.contains("side-open"));
      matchMedia("(max-width: 780px)").addEventListener("change", () => drawer(false));
    }
    $$("#bottom .ptabs button").forEach((btn) => {
      btn.onclick = () => showPanel(btn.dataset.panel);
    });
    $$("#docs .ptabs button").forEach((btn) => {
      btn.onclick = () => renderDocTab(btn.dataset.doc);
    });

    if (window.mermaid) {
      window.mermaid.initialize({
        startOnLoad: false,
        theme: "base",
        securityLevel: "strict",
        themeVariables: {
          background: "#242424",
          primaryColor: "#333333",
          primaryTextColor: "#f3f5f6",
          primaryBorderColor: "#666666",
          lineColor: "#97c4cf",
          secondaryColor: "#303337",
          tertiaryColor: "#2b2b2b",
          fontFamily: "Inter, system-ui, sans-serif",
        },
      });
    }
    if (!applyUrlHash()) loadProject(state.projects[0].id);
    window.addEventListener("hashchange", applyUrlHash);

    // Expose hook ONLY on loopback / explicit E2E sessions (not production GitHub Pages)
    const host = window.location.hostname;
    if (host === "localhost" || host === "127.0.0.1" || window.location.search.includes("e2e=1")) {
      window.__PRPL_IDE__ = {
        state,
        runCommand,
        runPrplTool,
        loadProject,
        openFile,
        postNativeApi,
        sanitizeDomTree,
      };
    }
    await renderDocTab("book");
  } catch (err) {
    setPill("#wasm-status", "WASM Error", "off");
    appendOutput("Initialization failed", String(err), "err");
  }
}

boot();
