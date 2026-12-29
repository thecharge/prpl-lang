// PRPL Browser IDE controller: Monaco Editor + Real Rust WASM LSP + Tier-0 VM + Browser WASM-JIT
import { createCommandRunner, runTarget } from "./commands.js";
import { renderDocView, sanitizeDomTree } from "./docs-view.js";
import {
  lessonLink,
  renderFileTreeView,
  renderOutlineView,
  renderProblemsView,
  renderTabsView,
  resizePane,
  updateStatusBar,
} from "./layout.js";
import { appendOutput, clearNode } from "./telemetry.js";
import { loadMonaco, registerMonacoLspProviders } from "./monaco-lsp.js";
import { messages } from "./messages.js";
import { decodeShareHash, encodeShareProject, encodeShareSnippet } from "./share.js";
import { EDITOR_OPTIONS, defineSndvTheme, initMermaid } from "./theme.js";
import {
  WasmLspClient,
  cancelWorkerRequests,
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
  confirmUnsavedEdits: true,
  confirmProjectSwitch: false,
  confirmDiscard: null,
};

function hasUnsavedEdits() {
  const base = state.currentProject?.files;
  if (!base) return false;
  const userFiles = Object.keys(state.files).filter((k) => !state.generatedFiles.has(k));
  const baseKeys = Object.keys(base);
  if (userFiles.length !== baseKeys.length) return true;
  return userFiles.some((k) => state.files[k] !== base[k]);
}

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
let astTimer = null;
function scheduleAstRefresh(immediate = false) {
  clearTimeout(astTimer);
  if (!$("#panel-ast").classList.contains("on")) return;
  if (immediate) return refreshAst();
  astTimer = setTimeout(refreshAst, 120);
}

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
      const result = await runInWorker(
        "tool",
        { cmd: "ast", source, options: { fileName: file, level, files: state.files } },
        15000,
        "ast",
      );
      if (result.cancelled) return;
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
  if (name === "ast") return scheduleAstRefresh(true);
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
  renderProblemsView(state, $, fileUri);
}

let outlineFrame = 0;
function renderOutline() {
  cancelAnimationFrame(outlineFrame);
  outlineFrame = requestAnimationFrame(() => renderOutlineView(state, $, fileUri));
}

function renderFileTree() {
  renderFileTreeView(state, $, selectFile);
}

function renderTabs() {
  renderTabsView(state, $, openFile, renderTabs);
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
    if (model === state.editor.getModel()) scheduleAstRefresh();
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
  const uriStr = fileUri(name);
  const existed = state.models.has(uriStr);
  const model = ensureModel(name);
  state.editor.setModel(model);
  scheduleAstRefresh();
  if (existed && state.pendingChanges.has(model)) {
    state.pendingChanges.get(model)();
  }
  renderFileTree();
  renderTabs();
  renderProblems();
  renderOutline();
  updateStatusBar(state, $);
}

function renderProjectList() {
  const ul = $("#project-list");
  if (!ul) return;
  const activeId = state.currentProject?.id || "";
  if (ul.children.length === state.projects.length) {
    for (const li of ul.children) li.className = li.dataset.projectId === activeId ? "on" : "";
    return;
  }
  clearNode(ul);
  const frag = document.createDocumentFragment();
  for (const p of state.projects) {
    const li = document.createElement("li");
    const count = Object.keys(p.files || {}).length;
    li.dataset.projectId = p.id;
    li.className = activeId === p.id ? "on" : "";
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
    frag.appendChild(li);
  }
  ul.appendChild(frag);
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
  const sources = Object.keys(files).filter((name) => name.endsWith(".prpl") && name !== state.activeFile);
  let next = 0;
  const schedule = typeof requestIdleCallback === "function"
    ? (fn) => requestIdleCallback(fn, { timeout: 120 })
    : (fn) => setTimeout(fn, 50);
  function step() {
    if (files !== state.files) return;
    const start = performance.now();
    while (next < sources.length) {
      ensureModel(sources[next++]);
      if (performance.now() - start >= 6) break;
    }
    if (next < sources.length) schedule(step);
  }
  if (sources.length) schedule(step);
}

function confirmProjectDiscard(nextId, confirm) {
  if (!confirm || !state.currentProject || state.currentProject.id === nextId || !hasUnsavedEdits()) {
    return true;
  }
  const ok = typeof state.confirmDiscard === "function"
    ? state.confirmDiscard(state.currentProject.name)
    : window.confirm(messages.unsavedEditsConfirm(state.currentProject.name));
  if (!ok) {
    const sel = $("#project");
    if (sel) sel.value = state.currentProject.id;
  }
  return Boolean(ok);
}

function applyProjectEngine(proj) {
  if (state.nativeApi) return;
  const jit = proj.default_engine === "wasm_jit";
  $("#engine").value = jit ? "jit" : "vm";
  setPill("#wasm-status", jit ? messages.jitActive : messages.wasmReady, jit ? "jit" : "on");
}

function loadProject(projId, { confirm = state.confirmProjectSwitch } = {}) {
  const proj = state.projects.find((p) => p.id === projId) || state.projects[0];
  if (!proj || !confirmProjectDiscard(proj.id, confirm)) return false;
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
  clearTimeout(astTimer);
  cancelWorkerRequests("ast");
  closeProjectModels();
  $("#args").value = proj.default_args || "";
  $("#tier").value = "";
  $("#fail-stage").value = "";
  $("#level").value = String(proj.default_level || 2);
  if (state.lsp) state.lsp.setLevel(proj.default_level || 2);
  configureProjectSpelling();
  applyProjectEngine(proj);
  updateCompilerOptions();
  openFile(proj.default_file || Object.keys(state.files)[0]);
  indexProjectFiles(state.files);
  appendOutput(
    messages.loadedProject(proj.name),
    messages.projectOpened(state.activeFile),
    "dim",
  );
  return true;
}

const runCommand = createCommandRunner({state, fileUri, postNativeApi, renderFileTree, showPanel});

async function renderDocTab(tab) {
  $$("#docs .ptabs button").forEach((b) => b.classList.toggle("on", b.dataset.doc === tab));
  await renderDocView({
    tab,
    raw: state.docs[tab] || "",
    view: $("#doc-view"),
    isTestSnippet,
    openSnippet,
  });
}

function openSharedProject(files, activeFile, explicitLevel) {
  if (!state.currentProject) loadProject("examples");
  state.files = { ...files };
  state.generatedFiles = new Set();
  state.revision++;
  state.openTabs = [];
  clearTimeout(astTimer);
  cancelWorkerRequests("ast");
  closeProjectModels();
  configureProjectSpelling();
  const target = activeFile && activeFile in state.files ? activeFile : Object.keys(state.files)[0];
  if (target) openFile(target);
  if (explicitLevel) {
    $("#level").value = String(explicitLevel);
    $("#level").dispatchEvent(new Event("change"));
  }
  if (target) runCommand(isTestSnippet(state.files[target] || "") ? "test" : "run");
}

function applyUrlHash() {
  const decoded = decodeShareHash(window.location.hash || "");
  if (!decoded) return false;
  if (decoded.kind === "example" && state.projects.some((p) => p.id === decoded.exampleId)) {
    $("#project").value = decoded.exampleId;
    loadProject(decoded.exampleId);
    runCommand("run");
    return true;
  }
  if (decoded.kind === "project") {
    openSharedProject(decoded.files, decoded.activeFile, decoded.level);
    return true;
  }
  if (decoded.kind === "snippet") {
    openSnippet(decoded.code, decoded.level);
    return true;
  }
  return false;
}

function updateCompilerOptions() {
  const mode = $("#engine").value;
  $("#optimize").disabled = mode !== "jit";
  $("#tree-shake").disabled = mode === "native";
}

function initEditorAndLsp(monaco, kbJson) {
  window.registerPrpl(monaco);
  defineSndvTheme(monaco);
  registerMonacoLspProviders(monaco, state, openFile, fileUri);
  state.lsp = new WasmLspClient(kbJson, 2, handleLspNotification);
  if (state.nativeApi) {
    const engSelect = $("#engine");
    const opt = document.createElement("option");
    opt.value = "native";
    opt.textContent = messages.nativeRuntime;
    engSelect.insertBefore(opt, engSelect.firstChild);
    engSelect.value = "native";
    setPill("#wasm-status", messages.nativeReady, "on");
  } else {
    setPill("#wasm-status", messages.wasmReady, "on");
  }
  setPill("#lsp-status", messages.lspReady, "on");
  state.editor = monaco.editor.create($("#editor"), EDITOR_OPTIONS);
  state.editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter, () => runCommand("run"));
}

async function copyShareHash(hash) {
  const url = `${window.location.origin}${window.location.pathname}${hash}`;
  window.history.replaceState(null, "", hash);
  try {
    await navigator.clipboard.writeText(url);
    appendOutput("$ share", messages.shareCopied(url.length), "ok");
  } catch (_) {
    appendOutput("$ share", messages.shareUpdated(url), "ok");
  }
}

async function shareCurrentFile() {
  const src = state.files[state.activeFile] || "";
  await copyShareHash(encodeShareSnippet(src, Number($("#level").value || 2)));
}

async function shareCurrentProject() {
  const files = Object.fromEntries(
    Object.entries(state.files).filter(([k]) => !state.generatedFiles.has(k)),
  );
  await copyShareHash(encodeShareProject(files, state.activeFile, Number($("#level").value || 2)));
}

function bindGlobalUiEvents() {
  $$("#layout [role=separator][aria-controls]").forEach((h) => resizePane(h, $));
  const toggleDocsBtn = $("#toggle-docs");
  if (toggleDocsBtn) {
    toggleDocsBtn.onclick = () => {
      $("#layout").classList.toggle("docs-hidden");
      state.editor.layout();
    };
  }
  const shareBtn = $("#share-btn");
  if (shareBtn) shareBtn.onclick = shareCurrentFile;
  window.addEventListener("beforeunload", (ev) => {
    if (!state.confirmUnsavedEdits || !hasUnsavedEdits()) return;
    ev.preventDefault();
    ev.returnValue = messages.unsavedEditsWarning;
  });
  document.addEventListener("keydown", (ev) => {
    if (ev.key !== "Escape") return;
    if (document.body.classList.contains("side-open")) {
      drawer(false);
      $("#toggle-side").focus();
    }
    const mt = $("#more-tools");
    if (mt && mt.open) mt.open = false;
  });
  document.addEventListener("click", (ev) => {
    const mt = $("#more-tools");
    if (mt && mt.open && !mt.contains(ev.target)) mt.open = false;
  });
}

function bindProjectAndToolbarEvents() {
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
    if (mode === "native") setPill("#wasm-status", messages.nativeReady, "on");
    else if (mode === "jit") setPill("#wasm-status", messages.jitActive, "jit");
    else setPill("#wasm-status", messages.wasmReady, "on");
    updateStatusBar(state, $);
  };
  $("#level").onchange = () => {
    if (state.lsp) state.lsp.setLevel(Number($("#level").value));
    renderProblems();
    updateStatusBar(state, $);
  };
  $("#new-file").onclick = () => {
    const name = window.prompt(messages.newFilePrompt, "demo.prpl");
    if (!name || !name.trim()) return;
    const clean = name.trim();
    if (!(clean in state.files)) {
      state.files[clean] = "";
      state.revision++;
    }
    selectFile(clean);
  };
  $$("#toolbar button[data-cmd]").forEach((btn) => {
    btn.addEventListener("mousedown", (event) => {
      if (event.button === 0 && state.editor?.hasTextFocus()) event.preventDefault();
    });
    btn.onclick = () => runCommand(btn.dataset.cmd, { coverage: btn.dataset.coverage === "1" });
  });
  const stopBtn = $("#stop-btn");
  if (stopBtn) stopBtn.onclick = () => stopPrplWorker(messages.executionStopped);
  const sideBtn = $("#toggle-side");
  if (sideBtn) {
    sideBtn.onclick = () => drawer(!document.body.classList.contains("side-open"));
    matchMedia("(max-width: 780px)").addEventListener("change", () => drawer(false));
  }
  $$("#bottom .ptabs button").forEach((btn) => { btn.onclick = () => showPanel(btn.dataset.panel); });
  $$("#docs .ptabs button").forEach((btn) => { btn.onclick = () => renderDocTab(btn.dataset.doc); });
}

function exposeTestHook() {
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
      hasUnsavedEdits,
      shareCurrentProject,
    };
  }
}

async function boot() {
  lessonLink($);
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
    initEditorAndLsp(monaco, docsResp.kb_json);
    bindGlobalUiEvents();
    bindProjectAndToolbarEvents();
    initMermaid();
    if (!applyUrlHash()) loadProject(state.projects[0].id);
    window.addEventListener("hashchange", applyUrlHash);
    exposeTestHook();
    await renderDocTab("book");
  } catch (err) {
    setPill("#wasm-status", messages.wasmError, "off");
    appendOutput(messages.initFailed, String(err), "err");
  }
}

boot();
