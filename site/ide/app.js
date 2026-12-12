// PRPL Browser IDE controller: Monaco Editor + Real Rust WASM LSP + Tier-0 VM + Browser WASM-JIT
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
  docs: {},
  currentProject: null,
  files: {},
  generatedFiles: new Set(),
  openTabs: [],
  activeFile: null,
  models: new Map(),
  diagnostics: new Map(),
  changeTimer: null,
  nativeApi: false,
};

async function postNativeApi(endpoint, payload) {
  const resp = await fetch(endpoint, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  if (!resp.ok) {
    throw new Error(`Native API ${endpoint} failed with HTTP ${resp.status}`);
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

function showPanel(name) {
  $$("#bottom .ptabs button").forEach((b) => b.classList.toggle("on", b.dataset.panel === name));
  $$("#bottom .panel").forEach((p) => p.classList.toggle("on", p.id === `panel-${name}`));
}

function appendOutput(header, body, cls = "") {
  const out = $("#output");
  out.innerHTML = "";
  const hdr = document.createElement("div");
  hdr.className = "cmd";
  hdr.textContent = header;
  out.appendChild(hdr);
  const pre = document.createElement("div");
  pre.className = cls;
  pre.textContent = body;
  out.appendChild(pre);
}

function loadMonaco() {
  return new Promise((resolve, reject) => {
    window.require.config({ paths: { vs: "./vendor/vs" } });
    window.require(["vs/editor/editor.main"], () => resolve(window.monaco), reject);
  });
}

function lspKindToMonaco(monaco, k) {
  const K = monaco.languages.CompletionItemKind;
  return (
    {
      2: K.Method,
      3: K.Function,
      5: K.Field,
      6: K.Variable,
      7: K.Class,
      9: K.Module,
      10: K.Enum,
      12: K.Function,
      13: K.Variable,
      14: K.Keyword,
      15: K.Snippet,
      20: K.EnumMember,
    }[k] || K.Text
  );
}

function lspSymbolKind(monaco, k) {
  const S = monaco.languages.SymbolKind;
  return { 5: S.Class, 10: S.Enum, 12: S.Function, 13: S.Variable }[k] || S.Variable;
}

function lspRangeToMonaco(monaco, r) {
  return new monaco.Range(
    r.start.line + 1,
    r.start.character + 1,
    r.end.line + 1,
    r.end.character + 1,
  );
}

function registerMonacoLspProviders(monaco) {
  monaco.languages.registerCompletionItemProvider("prpl", {
    triggerCharacters: [".", "@", '"'],
    provideCompletionItems(model, position) {
      if (!state.lsp) return { suggestions: [] };
      const word = model.getWordUntilPosition(position);
      const range = {
        startLineNumber: position.lineNumber,
        endLineNumber: position.lineNumber,
        startColumn: word.startColumn,
        endColumn: word.endColumn,
      };
      const items =
        state.lsp.request("textDocument/completion", {
          textDocument: { uri: model.uri.toString() },
          position: { line: position.lineNumber - 1, character: position.column - 1 },
        }) || [];
      return {
        suggestions: items.map((it) => ({
          label: it.label,
          kind: lspKindToMonaco(monaco, it.kind),
          detail: it.detail || "",
          documentation: it.documentation || "",
          insertText: it.insertText || it.label,
          range,
        })),
      };
    },
  });

  monaco.languages.registerHoverProvider("prpl", {
    provideHover(model, position) {
      if (!state.lsp) return null;
      const res = state.lsp.request("textDocument/hover", {
        textDocument: { uri: model.uri.toString() },
        position: { line: position.lineNumber - 1, character: position.column - 1 },
      });
      if (!res || !res.contents) return null;
      const val = typeof res.contents === "string" ? res.contents : res.contents.value || "";
      return { contents: [{ value: val }] };
    },
  });

  monaco.languages.registerDefinitionProvider("prpl", {
    provideDefinition(model, position) {
      if (!state.lsp) return null;
      const res = state.lsp.request("textDocument/definition", {
        textDocument: { uri: model.uri.toString() },
        position: { line: position.lineNumber - 1, character: position.column - 1 },
      });
      if (!res || !res.uri || !res.range) return null;
      return {
        uri: monaco.Uri.parse(res.uri),
        range: lspRangeToMonaco(monaco, res.range),
      };
    },
  });

  monaco.languages.registerDocumentSymbolProvider("prpl", {
    provideDocumentSymbols(model) {
      if (!state.lsp) return [];
      const syms =
        state.lsp.request("textDocument/documentSymbol", {
          textDocument: { uri: model.uri.toString() },
        }) || [];
      return syms.map((s) => {
        const range = lspRangeToMonaco(monaco, s.location ? s.location.range : s.range);
        return {
          name: s.name,
          kind: lspSymbolKind(monaco, s.kind),
          range,
          selectionRange: range,
        };
      });
    },
  });

  monaco.languages.registerCodeActionProvider("prpl", {
    provideCodeActions(model, range, context) {
      if (!state.lsp) return { actions: [], dispose() {} };
      const lspRange = range
        ? {
            start: { line: range.startLineNumber - 1, character: range.startColumn - 1 },
            end: { line: range.endLineNumber - 1, character: range.endColumn - 1 },
          }
        : { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } };
      const ctxDiags = (context && Array.isArray(context.markers) ? context.markers : []).map(
        (m) => ({
          range: {
            start: { line: m.startLineNumber - 1, character: m.startColumn - 1 },
            end: { line: m.endLineNumber - 1, character: m.endColumn - 1 },
          },
          code: m.code,
          message: m.message,
        }),
      );
      const actions =
        state.lsp.request("textDocument/codeAction", {
          textDocument: { uri: model.uri.toString() },
          range: lspRange,
          context: { diagnostics: ctxDiags },
        }) || [];
      return {
        actions: actions.map((a) => {
          const edits = [];
          const changes = a.edit && a.edit.changes ? a.edit.changes : {};
          for (const [uri, list] of Object.entries(changes)) {
            for (const ed of list) {
              edits.push({
                resource: monaco.Uri.parse(uri),
                textEdit: { range: lspRangeToMonaco(monaco, ed.range), text: ed.newText },
              });
            }
          }
          return { title: a.title, kind: "quickfix", edit: { edits } };
        }),
        dispose() {},
      };
    },
  });

  monaco.languages.registerDocumentFormattingEditProvider("prpl", {
    provideDocumentFormattingEdits(model) {
      if (!state.lsp) return [];
      const edits =
        state.lsp.request("textDocument/formatting", {
          textDocument: { uri: model.uri.toString() },
          options: { tabSize: 4, insertSpaces: true },
        }) || [];
      return edits.map((e) => ({
        range: lspRangeToMonaco(monaco, e.range),
        text: e.newText,
      }));
    },
  });

  monaco.languages.registerRenameProvider("prpl", {
    provideRenameEdits(model, position, newName) {
      if (!state.lsp) return { edits: [] };
      const wsEdit = state.lsp.request("textDocument/rename", {
        textDocument: { uri: model.uri.toString() },
        position: { line: position.lineNumber - 1, character: position.column - 1 },
        newName,
      });
      const edits = [];
      const changes = wsEdit && wsEdit.changes ? wsEdit.changes : {};
      for (const [uri, list] of Object.entries(changes)) {
        for (const ed of list) {
          edits.push({
            resource: monaco.Uri.parse(uri),
            textEdit: { range: lspRangeToMonaco(monaco, ed.range), text: ed.newText },
          });
        }
      }
      return { edits };
    },
  });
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
  ul.innerHTML = "";
  const uri = state.activeFile ? fileUri(state.activeFile) : null;
  const diags = (uri && state.diagnostics.get(uri)) || [];
  $("#problem-count").textContent = String(diags.length);
  if (!diags.length) {
    const li = document.createElement("li");
    li.className = "ok";
    li.textContent = "No problems in this file.";
    ul.appendChild(li);
    return;
  }
  for (const d of diags) {
    const li = document.createElement("li");
    const line = (d.range?.start?.line ?? 0) + 1;
    li.className = d.severity === 2 ? "warn" : "err";
    li.innerHTML = `<b>${d.code || "ERR"}</b><span>line ${line}: ${escapeHtml(d.message)}</span>`;
    li.onclick = () => {
      state.editor.revealLineInCenter(line);
      state.editor.setPosition({ lineNumber: line, column: 1 });
      state.editor.focus();
    };
    ul.appendChild(li);
  }
}

function renderOutline() {
  const ul = $("#outline");
  ul.innerHTML = "";
  if (!state.activeFile || !state.activeFile.endsWith(".prpl") || !state.lsp) return;
  const syms =
    state.lsp.request("textDocument/documentSymbol", {
      textDocument: { uri: fileUri(state.activeFile) },
    }) || [];
  for (const s of syms) {
    const li = document.createElement("li");
    const line = ((s.location ? s.location.range : s.range)?.start?.line ?? 0) + 1;
    const tag = { 5: "type", 10: "enum", 12: "fn", 13: "let" }[s.kind] || "sym";
    li.innerHTML = `<i>${tag}</i>${escapeHtml(s.name)}`;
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
  ul.innerHTML = "";
  for (const name of Object.keys(state.files).sort()) {
    const li = document.createElement("li");
    li.className = name === state.activeFile ? "file on" : "file";
    const badge = state.generatedFiles.has(name) ? '<span class="badge">out</span>' : "";
    li.innerHTML = `${escapeHtml(name)}${badge}`;
    li.onclick = () => openFile(name);
    ul.appendChild(li);
  }
}

function renderTabs() {
  const bar = $("#tabs");
  bar.innerHTML = "";
  for (const name of state.openTabs) {
    const div = document.createElement("div");
    div.className = name === state.activeFile ? "tab on" : "tab";
    div.textContent = name;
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
  model.onDidChangeContent(() => {
    const text = model.getValue();
    state.files[name] = text;
    if (name.endsWith(".prpl") && state.lsp) {
      clearTimeout(state.changeTimer);
      state.changeTimer = setTimeout(() => {
        state.lsp.didChange(uriStr, text);
        renderOutline();
      }, 120);
    }
  });
  state.models.set(uriStr, model);
  if (name.endsWith(".prpl") && state.lsp) {
    state.lsp.didOpen(uriStr, state.files[name] || "");
  }
  return model;
}

function openFile(name) {
  if (!(name in state.files)) return;
  if (!state.openTabs.includes(name)) state.openTabs.push(name);
  state.activeFile = name;
  const model = ensureModel(name);
  state.editor.setModel(model);
  if (name.endsWith(".prpl") && state.lsp) {
    state.lsp.didChange(fileUri(name), model.getValue());
  }
  renderFileTree();
  renderTabs();
  renderProblems();
  renderOutline();
}

function loadProject(projId) {
  const proj = state.projects.find((p) => p.id === projId) || state.projects[0];
  if (!proj) return;
  state.currentProject = proj;
  state.files = { ...proj.files };
  state.generatedFiles.clear();
  state.openTabs = [];
  for (const [uriStr, model] of state.models.entries()) {
    if (state.lsp && uriStr.endsWith(".prpl")) {
      state.lsp.didClose(uriStr);
    }
    model.dispose();
  }
  state.models.clear();
  state.diagnostics.clear();
  $("#level").value = String(proj.default_level || 2);
  if (state.lsp) state.lsp.setLevel(proj.default_level || 2);
  for (const name of Object.keys(state.files)) {
    if (name.endsWith(".prpl")) ensureModel(name);
  }
  openFile(proj.default_file || Object.keys(state.files)[0]);
  appendOutput(
    `$ loaded project: ${proj.name}`,
    `Opened ${state.activeFile}. Press Run (Ctrl+Enter) or switch Engine to Browser WASM-JIT.`,
    "dim",
  );
}

async function runCommand(cmd, extra = {}) {
  if (!state.activeFile) return;
  const source = state.files[state.activeFile] || "";
  const level = Number($("#level").value || 2);
  const engine = $("#engine").value;
  const tier = $("#tier").value;
  const args = ($("#args").value || "").trim().split(/\s+/).filter(Boolean);
  const failStage = ($("#fail-stage").value || "").trim();
  const trace = $("#trace").checked;

  document.body.classList.add("busy");
  const stopBtn = $("#stop-btn");
  if (stopBtn) stopBtn.hidden = false;
  try {
    if (engine === "native" && state.nativeApi) {
      const t0 = performance.now();
      const basePayload = {
        source,
        file_name: state.activeFile,
        files: state.files,
        level,
      };
      if (cmd === "run") {
        const res = await postNativeApi("/api/run", {
          ...basePayload,
          vm: true,
          args,
          fail_stage: failStage,
          trace,
        });
        const elapsedMs = Math.round(performance.now() - t0);
        if (res.written_files) {
          for (const [fname, content] of Object.entries(res.written_files)) {
            state.files[fname] = content;
            state.generatedFiles.add(fname);
            const existing = state.models.get(fileUri(fname));
            if (existing) existing.setValue(content);
          }
          renderFileTree();
        }
        const body = [res.stdout, res.stderr].filter(Boolean).join("\n");
        const hdr = `$ prpl run --vm --level ${level} ${state.activeFile}  [native Docker | ${elapsedMs} ms | exit ${res.exit_code}]`;
        appendOutput(hdr, body || "(no output)", res.exit_code === 0 ? "" : "err");
        showPanel("output");
        return;
      }
      if (cmd === "check") {
        const res = await postNativeApi("/api/check", basePayload);
        const body = [res.stdout, res.stderr].filter(Boolean).join("\n");
        appendOutput(
          `$ prpl check --json ${state.activeFile}  [native Docker | exit ${res.exit_code}]`,
          body || "(no output)",
          res.exit_code === 0 ? "" : "err",
        );
        showPanel("output");
        return;
      }
      if (cmd === "fmt") {
        const res = await postNativeApi("/api/fmt", basePayload);
        if (res.formatted !== undefined && !res.canonical) {
          const model = state.models.get(fileUri(state.activeFile));
          if (model) model.setValue(res.formatted);
        }
        const body = res.canonical ? "Already canonical." : "Formatted to canonical PRPL.";
        appendOutput(
          `$ prpl fmt ${state.activeFile}  [native Docker | exit ${res.exit_code}]`,
          res.stderr ? `${body}\n${res.stderr}` : body,
          res.exit_code === 0 ? "" : "err",
        );
        showPanel("output");
        return;
      }
      if (cmd === "fix") {
        const res = await postNativeApi("/api/fix", basePayload);
        if (res.changed && res.patched !== undefined) {
          const model = state.models.get(fileUri(state.activeFile));
          if (model) model.setValue(res.patched);
        }
        const body = [res.stdout, res.stderr].filter(Boolean).join("\n");
        appendOutput(
          `$ prpl fix ${state.activeFile}  [native Docker | exit ${res.exit_code}]`,
          body || "(no fixes needed)",
          res.exit_code === 0 ? "" : "err",
        );
        showPanel("output");
        return;
      }
      if (cmd === "test") {
        const res = await postNativeApi("/api/test", {
          ...basePayload,
          tier,
          coverage: Boolean(extra.coverage),
        });
        const label = extra.coverage ? "test --coverage" : "test";
        const body = [res.stdout, res.stderr].filter(Boolean).join("\n");
        appendOutput(
          `$ prpl ${label} ${state.activeFile}  [native Docker | exit ${res.exit_code}]`,
          body || "(no output)",
          res.exit_code === 0 ? "" : "err",
        );
        showPanel("output");
        return;
      }
      const res = await postNativeApi("/api/tool", { ...basePayload, tool: cmd });
      const body = [res.stdout, res.stderr].filter(Boolean).join("\n");
      if (cmd === "ast") {
        $("#ast").textContent = body;
        showPanel("ast");
        return;
      }
      appendOutput(
        `$ prpl ${cmd} ${state.activeFile}  [native Docker | exit ${res.exit_code}]`,
        body || "(no output)",
        res.exit_code === 0 ? "" : "err",
      );
      showPanel("output");
      return;
    }

    if (cmd === "run") {
      if (engine === "jit") {
        const res = await runInWorker("jit", {
          source,
          options: { fileName: state.activeFile, level, files: state.files },
        });
        $("#wat-view").textContent =
          res.wat || res.stderr || "No WAT generated (check compilation error in Output).";
        const body = [res.stdout, res.stderr].filter(Boolean).join("\n");
        const hdr = `$ prpl run --backend wasm-lite ${state.activeFile}  [${res.wasmSize} bytes .wasm | compile ${res.compileMs} ms | exec ${res.elapsedMs} ms | exit ${res.exit_code}]`;
        appendOutput(hdr, body || "(no output)", res.exit_code === 0 ? "ok" : "err");
        showPanel("output");
      } else {
        const res = await runInWorker("vm", {
          source,
          options: {
            fileName: state.activeFile,
            level,
            files: state.files,
            args,
            failStage,
            trace,
          },
        });
        if (res.written_files) {
          for (const [fname, content] of Object.entries(res.written_files)) {
            state.files[fname] = content;
            state.generatedFiles.add(fname);
            const existing = state.models.get(fileUri(fname));
            if (existing) existing.setValue(content);
          }
          renderFileTree();
        }
        const body = [res.stdout, res.stderr].filter(Boolean).join("\n");
        const hdr = `$ prpl run --vm --level ${level} ${state.activeFile}  [${res.steps} steps | ${res.peak_bytes} B peak | ${res.elapsedMs} ms | exit ${res.exit_code}]`;
        appendOutput(hdr, body || "(no output)", res.exit_code === 0 ? "" : "err");
        showPanel("output");
      }
      return;
    }

    const res = await runInWorker("tool", {
      cmd,
      source,
      options: {
        fileName: state.activeFile,
        level,
        files: state.files,
        tier,
        coverage: Boolean(extra.coverage),
      },
    });

    if (cmd === "fix" && res.count > 0 && res.patched !== undefined) {
      const model = state.models.get(fileUri(state.activeFile));
      if (model) model.setValue(res.patched);
    }
    if (cmd === "fmt" && res.formatted !== undefined && !res.canonical) {
      const model = state.models.get(fileUri(state.activeFile));
      if (model) model.setValue(res.formatted);
    }
    if (cmd === "ast") {
      $("#ast").textContent = res.output || "";
      showPanel("ast");
      return;
    }
    const label = extra.coverage ? "test --coverage" : cmd;
    appendOutput(
      `$ prpl ${label} ${state.activeFile}  [exit ${res.exit_code ?? 0}]`,
      res.output || "(no output)",
      (res.exit_code ?? 0) === 0 ? "" : "err",
    );
    showPanel("output");
  } finally {
    document.body.classList.remove("busy");
    if (stopBtn) stopBtn.hidden = true;
  }
}

async function renderDocTab(tab) {
  $$("#docs .ptabs button").forEach((b) => b.classList.toggle("on", b.dataset.doc === tab));
  const view = $("#doc-view");
  const raw = state.docs[tab] || "";
  if (tab === "llms") {
    view.innerHTML = `<pre><code>${escapeHtml(raw)}</code></pre>`;
    return;
  }
  view.innerHTML = window.marked ? window.marked.parse(raw) : `<pre>${escapeHtml(raw)}</pre>`;
  // Add 1-click "Try in Editor" button to every PRPL code fence
  view.querySelectorAll("pre > code.language-prpl").forEach((codeEl) => {
    const pre = codeEl.parentElement;
    const btn = document.createElement("button");
    btn.className = "try-btn";
    btn.textContent = "Try in Editor";
    btn.onclick = () => {
      const snippet = codeEl.textContent || "";
      state.files["scratch.prpl"] = snippet;
      const existing = state.models.get(fileUri("scratch.prpl"));
      if (existing) existing.setValue(snippet);
      openFile("scratch.prpl");
      runCommand("run");
    };
    pre.appendChild(btn);
  });
  // Render mermaid diagrams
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

function escapeHtml(s) {
  return String(s)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
}

async function boot() {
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
    registerMonacoLspProviders(monaco);

    state.lsp = new WasmLspClient(docsResp.kb_json, 2, handleLspNotification);
    if (state.nativeApi) {
      const engSelect = $("#engine");
      const opt = document.createElement("option");
      opt.value = "native";
      opt.textContent = "Native prpl (Docker)";
      engSelect.insertBefore(opt, engSelect.firstChild);
      engSelect.value = "native";
      setPill("#wasm-status", "Native prpl Ready", "on");
    } else {
      setPill("#wasm-status", "Rust WASM Ready", "on");
    }
    setPill("#lsp-status", "LSP Ready", "on");

    state.editor = monaco.editor.create($("#editor"), {
      theme: "prpl-dark",
      automaticLayout: true,
      fixedOverflowWidgets: true,
      minimap: { enabled: false },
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
    const toggleDocsBtn = $("#toggle-docs");
    if (toggleDocsBtn) {
      toggleDocsBtn.onclick = () => {
        $("#layout").classList.toggle("docs-hidden");
        state.editor.layout();
      };
    }

    const projSelect = $("#project");
    for (const p of state.projects) {
      const opt = document.createElement("option");
      opt.value = p.id;
      opt.textContent = p.name;
      projSelect.appendChild(opt);
    }
    projSelect.onchange = () => loadProject(projSelect.value);

    $("#engine").onchange = () => {
      const mode = $("#engine").value;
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
        state.files[clean] = clean.endsWith(".prpl") ? 'print("Hello from PRPL!")\n' : "";
      }
      openFile(clean);
    };

    $$("#toolbar button[data-cmd]").forEach((btn) => {
      btn.onclick = () =>
        runCommand(btn.dataset.cmd, { coverage: btn.dataset.coverage === "1" });
    });
    const stopBtn = $("#stop-btn");
    if (stopBtn) {
      stopBtn.onclick = () => stopPrplWorker("Execution stopped by user.");
    }
    $$("#bottom .ptabs button").forEach((btn) => {
      btn.onclick = () => showPanel(btn.dataset.panel);
    });
    $$("#docs .ptabs button").forEach((btn) => {
      btn.onclick = () => renderDocTab(btn.dataset.doc);
    });

    if (window.mermaid) {
      window.mermaid.initialize({ startOnLoad: false, theme: "dark" });
    }
    loadProject(state.projects[0].id);
    await renderDocTab("book");

    // Expose hook for automated Playwright E2E verification
    window.__PRPL_IDE__ = { state, runCommand, runPrplTool, loadProject, openFile, postNativeApi };
  } catch (err) {
    setPill("#wasm-status", "WASM Error", "off");
    appendOutput("Initialization failed", String(err), "err");
  }
}

boot();
