// The PRPL web IDE. It talks to the VM service through /api and /lsp.
const $ = (s) => document.querySelector(s);
const state = { root: "/workspaces", project: null, files: [], models: new Map(), open: [], current: null, lsp: null, lspDiags: new Map(),
  coverage: [], editor: null, monaco: null };

async function api(path, opts = {}) {
  const r = await fetch(path, opts);
  if (!r.ok) throw new Error(`${r.status}: ${await r.text()}`);
  const type = r.headers.get("content-type") || "";
  return type.includes("json") ? r.json() : r.text();
}
const fileUri = (path) => `file://${state.root}/${state.project}/${path}`;
const pathOf = (uri) => decodeURIComponent(uri).replace(`file://${state.root}/${state.project}/`, "");
const langOf = (path) => path.endsWith(".prpl") ? "prpl" : path.endsWith(".md") ? "markdown"
  : path.endsWith(".json") ? "json" : path.endsWith(".toml") ? "ini" : "plaintext";
function esc(s) { return s.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]); }
function level() { return $("#level").value ? Number($("#level").value) : null; }

// ---- projects and files
async function loadProjects(select) {
  const names = await api("/api/projects");
  $("#project").innerHTML = names.map((n) => `<option>${n}</option>`).join("");
  const want = select || localStorage.getItem("prpl.project") || (names.includes("book") ? "book" : names[0]);
  $("#project").value = want;
  await openProject(want);
}

async function openProject(name) {
  state.project = name; localStorage.setItem("prpl.project", name);
  for (const m of state.models.values()) m.dispose();
  state.models.clear(); state.open = []; state.current = null; state.lspDiags.clear();
  renderTabs(); renderProblems();
  await refreshFiles();
  startLsp();
  const first = state.files.find((f) => f.path === "main.prpl") || state.files.find((f) => f.path.endsWith("_test.prpl"))
    || state.files.find((f) => f.path.endsWith(".prpl"));
  if (first) await openFile(first.path);
  showDoc("book");
}

async function refreshFiles() {
  state.files = await api(`/api/projects/${state.project}/files`);
  const tree = {};
  for (const f of state.files) {
    const parts = f.path.split("/"); let node = tree;
    parts.forEach((p, i) => { node[p] = node[p] || (i === parts.length - 1 ? { __file: f.path } : {}); node = node[p]; });
  }
  const render = (node, depth) => Object.keys(node).sort((a, b) => {
    const fa = !!node[a].__file, fb = !!node[b].__file; return fa === fb ? a.localeCompare(b) : (fa ? 1 : -1);
  }).map((k) => node[k].__file
    ? `<li class="file${node[k].__file === state.current ? " on" : ""}" data-path="${node[k].__file}" style="padding-left:${depth * 12 + 8}px">${esc(k)}</li>`
    : `<li class="dir" style="padding-left:${depth * 12 + 8}px"><details ${k === "docs" ? "" : "open"}><summary>${esc(k)}</summary><ul>${render(node[k], depth + 1)}</ul></details></li>`).join("");
  $("#files").innerHTML = render(tree, 0);
}

async function reloadOpen() {
  for (const p of state.open) {
    const m = state.models.get(p); if (!m) continue;
    const text = await api(`/api/projects/${state.project}/file?path=${encodeURIComponent(p)}`);
    if (text !== m.getValue()) { m.prplSaved = text; m.setValue(text); }
  }
  await refreshFiles();
}

async function ensureModel(path) {
  const monaco = state.monaco;
  let model = state.models.get(path);
  if (!model) {
    const text = await api(`/api/projects/${state.project}/file?path=${encodeURIComponent(path)}`);
    model = monaco.editor.getModel(monaco.Uri.parse(fileUri(path))) || monaco.editor.createModel(text, langOf(path), monaco.Uri.parse(fileUri(path)));
    model.prplSaved = text;
    state.models.set(path, model);
    if (langOf(path) === "prpl" && state.lsp) state.lsp.ready.then(() => state.lsp.didOpen(fileUri(path), text));
    model.onDidChangeContent(() => {
      renderTabs();
      model.prplPending = true;
      clearTimeout(model.prplTimer);
      model.prplTimer = setTimeout(() => flush(model), 250);
    });
  }
  return model;
}

async function openFile(path, selection) {
  const model = await ensureModel(path);
  if (!state.open.includes(path)) state.open.push(path);
  state.current = path;
  state.editor.setModel(model);
  if (selection) { state.editor.setSelection(selection); state.editor.revealLineInCenter(selection.startLineNumber); }
  state.editor.focus();
  renderTabs(); refreshFilesHighlight(); refreshOutline(); applyCoverage();
}

function refreshFilesHighlight() {
  document.querySelectorAll("#files li.file").forEach((li) => li.classList.toggle("on", li.dataset.path === state.current));
}

function renderTabs() {
  $("#tabs").innerHTML = state.open.map((p) => {
    const m = state.models.get(p); const dirty = m && m.getValue() !== m.prplSaved;
    return `<span class="tab${p === state.current ? " on" : ""}" data-path="${p}">${esc(p.split("/").pop())}${dirty ? " ●" : ""}<b data-close="${p}">×</b></span>`;
  }).join("");
}

// Send unsent edits now, so a request never sees old text.
function flush(model) {
  clearTimeout(model.prplTimer);
  if (model.prplPending && state.lsp && model.getLanguageId() === "prpl") {
    model.prplPending = false;
    state.lsp.didChange(model.uri.toString(), model.getValue());
  }
}

async function save(path = state.current) {
  const m = state.models.get(path); if (!m) return;
  await api(`/api/projects/${state.project}/file?path=${encodeURIComponent(path)}`, { method: "PUT", body: m.getValue() });
  m.prplSaved = m.getValue(); renderTabs();
}
async function saveAll() { for (const p of state.open) { const m = state.models.get(p); if (m && m.getValue() !== m.prplSaved) await save(p); } }

// ---- language server
function startLsp() {
  if (state.lsp) state.lsp.stop();
  const proto = location.protocol === "https:" ? "wss" : "ws";
  const client = new LspClient(`${proto}://${location.host}/lsp?project=${state.project}`, `file://${state.root}/${state.project}`, level(),
    (on) => { const el = $("#lsp-status"); el.classList.toggle("off", !on); el.classList.toggle("on", on); });
  client.on("textDocument/publishDiagnostics", (p) => {
    state.lspDiags.set(p.uri, p.diagnostics);
    const model = state.monaco.editor.getModel(state.monaco.Uri.parse(p.uri));
    if (model) state.monaco.editor.setModelMarkers(model, "prpl", p.diagnostics.map(toMarker));
    renderProblems(); refreshOutline();
  });
  state.lsp = client;
  client.start().catch((e) => out(`Language server: ${e.message}\n`, "err"));
}

function toMarker(d) {
  const S = state.monaco.MarkerSeverity;
  return { startLineNumber: d.range.start.line + 1, startColumn: d.range.start.character + 1, endLineNumber: d.range.end.line + 1,
    endColumn: d.range.end.character + 1, message: d.message, code: d.code || undefined,
    severity: d.severity === 1 ? S.Error : d.severity === 2 ? S.Warning : S.Info, source: "prpl" };
}

function renderProblems() {
  const rows = [];
  for (const [uri, diags] of state.lspDiags) for (const d of diags) rows.push({ uri, d });
  $("#problem-count").textContent = rows.length;
  $("#problems").innerHTML = rows.length ? rows.map(({ uri, d }, i) =>
    `<li data-i="${i}" class="${d.severity === 1 ? "err" : "warn"}"><b>${d.code || ""}</b> ${esc(pathOf(uri))}:${d.range.start.line + 1} ${esc(d.message.split("\n")[0])}</li>`).join("")
    : "<li class='ok'>No problems.</li>";
  $("#problems").onclick = (ev) => {
    const li = ev.target.closest("li[data-i]"); if (!li) return;
    const { uri, d } = rows[Number(li.dataset.i)];
    openFile(pathOf(uri), new state.monaco.Selection(d.range.start.line + 1, d.range.start.character + 1, d.range.start.line + 1, d.range.end.character + 1));
  };
}

async function refreshOutline() {
  if (!state.lsp || !state.current || langOf(state.current) !== "prpl") { $("#outline").innerHTML = ""; return; }
  await state.lsp.ready;
  const syms = await state.lsp.request("textDocument/documentSymbol", { textDocument: { uri: fileUri(state.current) } }).catch(() => []);
  const icon = { 12: "fn", 5: "type", 10: "enum", 13: "let" };
  $("#outline").innerHTML = (syms || []).map((s) => `<li data-line="${s.range.start.line + 1}"><i>${icon[s.kind] || ""}</i> ${esc(s.name)}</li>`).join("");
}

function registerProviders(monaco) {
  monaco.languages.registerCompletionItemProvider("prpl", {
    triggerCharacters: [".", "@", '"', "/"],
    async provideCompletionItems(model, position) {
      if (!state.lsp) return { suggestions: [] };
      flush(model);
      const items = await state.lsp.request("textDocument/completion", { textDocument: { uri: model.uri.toString() }, position: Lsp.pos(position) });
      const word = model.getWordUntilPosition(position);
      const range = new monaco.Range(position.lineNumber, word.startColumn, position.lineNumber, word.endColumn);
      return { suggestions: (items || []).map((i) => ({ label: i.label, kind: Lsp.kind(monaco, i.kind), detail: i.detail,
        documentation: i.documentation ? { value: i.documentation } : undefined, insertText: i.insertText || i.label,
        insertTextRules: i.insertTextFormat === 2 ? monaco.languages.CompletionItemInsertTextRule.InsertAsSnippet : undefined, range })) };
    },
  });
  monaco.languages.registerHoverProvider("prpl", {
    async provideHover(model, position) {
      if (!state.lsp) return null;
      flush(model);
      const h = await state.lsp.request("textDocument/hover", { textDocument: { uri: model.uri.toString() }, position: Lsp.pos(position) });
      return h ? { contents: [{ value: h.contents.value }] } : null;
    },
  });
  monaco.languages.registerDefinitionProvider("prpl", {
    async provideDefinition(model, position) {
      if (!state.lsp) return null;
      flush(model);
      const d = await state.lsp.request("textDocument/definition", { textDocument: { uri: model.uri.toString() }, position: Lsp.pos(position) });
      if (!d) return null;
      await ensureModel(pathOf(d.uri));  // Monaco needs the target model; the editor opener then shows it
      return { uri: monaco.Uri.parse(d.uri), range: Lsp.range(monaco, d.range) };
    },
  });
  monaco.languages.registerDocumentSymbolProvider("prpl", {
    async provideDocumentSymbols(model) {
      if (!state.lsp) return [];
      flush(model);
      const syms = await state.lsp.request("textDocument/documentSymbol", { textDocument: { uri: model.uri.toString() } });
      return (syms || []).map((s) => ({ name: s.name, kind: Lsp.symbolKind(monaco, s.kind), range: Lsp.range(monaco, s.range),
        selectionRange: Lsp.range(monaco, s.selectionRange), detail: "", tags: [] }));
    },
  });
  monaco.languages.registerCodeActionProvider("prpl", {
    async provideCodeActions(model, range) {
      if (!state.lsp) return { actions: [], dispose() {} };
      flush(model);
      const diags = (state.lspDiags.get(model.uri.toString()) || []).filter((d) => d.range.start.line + 1 <= range.endLineNumber && d.range.end.line + 1 >= range.startLineNumber);
      const acts = await state.lsp.request("textDocument/codeAction", { textDocument: { uri: model.uri.toString() },
        range: { start: Lsp.pos(range.getStartPosition()), end: Lsp.pos(range.getEndPosition()) }, context: { diagnostics: diags } });
      return { actions: (acts || []).map((a) => ({ title: a.title, kind: "quickfix", isPreferred: true,
        edit: { edits: (a.edit.changes[model.uri.toString()] || []).map((e) => ({ resource: model.uri, textEdit: { range: Lsp.range(monaco, e.range), text: e.newText }, versionId: undefined })) } })),
      dispose() {} };
    },
  });
  monaco.editor.registerEditorOpener({
    openCodeEditor(_source, resource, selectionOrPosition) {
      const sel = selectionOrPosition && selectionOrPosition.startLineNumber ? selectionOrPosition
        : selectionOrPosition ? new monaco.Selection(selectionOrPosition.lineNumber, selectionOrPosition.column, selectionOrPosition.lineNumber, selectionOrPosition.column) : undefined;
      openFile(pathOf(resource.toString()), sel); return true;
    },
  });
}

// ---- commands
function out(text, cls = "") { const o = $("#output"); o.insertAdjacentHTML("beforeend", `<span class="${cls}">${esc(text)}</span>`); o.scrollTop = o.scrollHeight; }
function showPanel(name) {
  document.querySelectorAll("#bottom .ptabs button").forEach((b) => b.classList.toggle("on", b.dataset.panel === name));
  document.querySelectorAll("#bottom .panel").forEach((p) => p.classList.toggle("on", p.id === `panel-${name}`));
}

async function runCommand(cmd, extra = {}) {
  if (!state.current && !["doc", "mutate"].includes(cmd)) return;
  $("#output").innerHTML = "";
  await saveAll();
  const inputs = $("#args").value.trim();
  const flags = { level: level(), memory: $("#memory").value, trace: $("#trace").checked, tier: $("#tier").value || null,
    ci: $("#ci").checked, args: inputs ? inputs.split(/\s+/) : [], fail_stage: $("#fail-stage").value.trim() || null, ...extra };
  const target = ["doc", "mutate"].includes(cmd) ? "." : state.current;
  $("#output").innerHTML = ""; showPanel("output");
  document.body.classList.add("busy");
  out(`$ prpl ${cmd} ${target} …\n`, "cmd");
  try {
    const r = await api(`/api/projects/${state.project}/run`, { method: "POST", headers: { "content-type": "application/json" },
      body: JSON.stringify({ command: cmd, path: target, flags }) });
    $("#output").innerHTML = "";
    out(`$ ${r.command}\n`, "cmd");
    if (r.stdout) out(r.stdout);
    if (r.stderr) out(r.stderr, r.exit === 0 ? "dim" : "err");
    out(`\n(exit code ${r.exit}, ${r.ms} ms)\n`, r.exit === 0 ? "ok" : "err");
    if (cmd === "ast" && r.exit === 0) renderAst(r.stdout);
    if (cmd === "test" && extra.coverage) parseCoverage(r.stdout);
    if (cmd === "doc") { await refreshFiles(); showDoc("book"); }
    if (cmd === "test") await refreshFiles();  // snapshots may be new
    if (cmd === "check" && r.exit === 3) showPanel("problems");
    if (cmd === "fix") await reloadOpen();  // fix rewrites files on disk
    if (cmd === "lock") await refreshFiles();
  } catch (e) {
    out(`${e.message}\n`, "err");
  } finally { document.body.classList.remove("busy"); }
}

function renderAst(json) {
  let data; try { data = JSON.parse(json); } catch (e) { return; }
  const node = (v, k) => {
    if (v && typeof v === "object") {
      const entries = Array.isArray(v) ? v.map((x, i) => [i, x]) : Object.entries(v);
      const label = Array.isArray(v) ? `[${v.length}]` : (v.name ? `${v.kind || ""} ${v.name}` : "{…}");
      return `<details ${k === undefined ? "open" : ""}><summary><b>${esc(String(k ?? "ast"))}</b> ${esc(label)}</summary>${entries.map(([kk, vv]) => node(vv, kk)).join("")}</details>`;
    }
    return `<div class="leaf"><b>${esc(String(k))}</b>: ${esc(JSON.stringify(v))}</div>`;
  };
  $("#ast").innerHTML = node(data); showPanel("ast");
}

function parseCoverage(stdout) {
  state.coverage = [];
  for (const m of stdout.matchAll(/^\s+(\S+\.prpl): lines ([\d, ]+) never ran/gm)) {
    state.coverage.push({ file: m[1], lines: m[2].split(",").map((x) => Number(x.trim())) });
  }
  applyCoverage();
}

function applyCoverage() {
  if (!state.editor) return;
  const name = state.current ? state.current.split("/").pop() : "";
  const lines = (state.coverage.find((c) => c.file === name) || { lines: [] }).lines;
  state.covDeco = state.editor.deltaDecorations(state.covDeco || [], lines.map((l) => ({
    range: new state.monaco.Range(l, 1, l, 1), options: { isWholeLine: true, className: "never-ran", glyphMarginClassName: "never-ran-glyph", hoverMessage: { value: "This line never ran in the tests." } } })));
}

// ---- docs panel
let docMode = "book";
async function showDoc(kind, page = "index.md") {
  docMode = kind;
  document.querySelectorAll("#docs .ptabs button").forEach((b) => b.classList.toggle("on", b.dataset.doc === kind));
  const view = $("#doc-view");
  try {
    let md;
    if (kind === "book") {
      if (!state.files.some((f) => f.path === "docs/index.md")) {
        view.innerHTML = `<p>This project has no book yet.</p><p>Add <code>kb.toml</code> and tests with <code>@doc("01-start/01-page")</code>, then press <b>Doc</b>.</p>`;
        return;
      }
      md = await api(`/api/projects/${state.project}/file?path=${encodeURIComponent("docs/" + page)}`);
      view.dataset.page = page;
    } else {
      md = await api(`/api/reference/${kind}`);
    }
    view.innerHTML = kind === "llms" ? `<pre>${esc(md)}</pre>` : marked.parse(md);
    view.scrollTop = 0;
    view.querySelectorAll("pre code.language-mermaid").forEach((c, i) => {
      const div = document.createElement("div"); div.className = "mermaid"; div.textContent = c.textContent;
      c.parentElement.replaceWith(div);
    });
    if (window.mermaid) mermaid.run({ querySelector: "#doc-view .mermaid" }).catch(() => {});
    view.querySelectorAll("pre code.language-prpl").forEach((c) => {
      state.monaco.editor.colorize(c.textContent, "prpl", {}).then((html) => { c.innerHTML = html; });
    });
    view.querySelectorAll("p").forEach((p) => {  // the footer names the test: make it a link
      const m = p.textContent.match(/test (.+?) in (\S+\.prpl) \(line (\d+)\)/);
      if (m) p.insertAdjacentHTML("beforeend", ` <a href="#" class="open-test" data-file="${m[2]}" data-line="${m[3]}">Open the test</a>`);
    });
  } catch (e) { view.textContent = e.message; }
}

function docLink(ev) {
  const a = ev.target.closest("a"); if (!a) return;
  if (a.classList.contains("open-test")) {
    ev.preventDefault();
    const f = state.files.find((x) => x.path.endsWith(a.dataset.file));
    if (f) openFile(f.path, new state.monaco.Selection(Number(a.dataset.line), 1, Number(a.dataset.line), 1));
    return;
  }
  const href = a.getAttribute("href") || "";
  if (docMode === "book" && href.endsWith(".md") && !href.startsWith("http")) {
    ev.preventDefault();
    const base = ($("#doc-view").dataset.page || "index.md").split("/").slice(0, -1);
    for (const part of href.split("/")) { if (part === "..") base.pop(); else if (part !== ".") base.push(part); }
    showDoc("book", base.join("/"));
  }
}

// ---- start
function wire() {
  $("#project").onchange = (e) => openProject(e.target.value);
  $("#new-project").onclick = async () => {
    const name = prompt("Project name (lowercase letters, digits, dashes):"); if (!name) return;
    const template = prompt("Template: scratch, book, or examples", "scratch") || "scratch";
    try { await api("/api/projects", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ name, template }) }); await loadProjects(name); }
    catch (e) { alert(e.message); }
  };
  $("#new-file").onclick = async () => {
    const path = prompt("File path, for example util.prpl or lib/math.prpl:"); if (!path) return;
    await api(`/api/projects/${state.project}/file?path=${encodeURIComponent(path)}`, { method: "PUT", body: "" });
    await refreshFiles(); await openFile(path);
  };
  $("#files").onclick = (e) => { const li = e.target.closest("li.file"); if (li) openFile(li.dataset.path); };
  $("#outline").onclick = (e) => { const li = e.target.closest("li[data-line]"); if (li) { const l = Number(li.dataset.line); openFile(state.current, new state.monaco.Selection(l, 1, l, 1)); } };
  $("#tabs").onclick = (e) => {
    if (e.target.dataset.close) {
      const p = e.target.dataset.close; state.open = state.open.filter((x) => x !== p);
      if (state.current === p) { state.current = null; if (state.open.length) openFile(state.open[state.open.length - 1]); else state.editor.setModel(null); }
      renderTabs(); return;
    }
    const t = e.target.closest(".tab"); if (t) openFile(t.dataset.path);
  };
  $("#toolbar").onclick = (e) => {
    const b = e.target.closest("button"); if (!b) return;
    runCommand(b.dataset.cmd, b.dataset.coverage ? { coverage: true } : b.dataset.update ? { update: true } : {});
  };
  document.querySelectorAll("#bottom .ptabs button").forEach((b) => { b.onclick = () => showPanel(b.dataset.panel); });
  document.querySelectorAll("#docs .ptabs button").forEach((b) => { b.onclick = () => showDoc(b.dataset.doc); });
  $("#doc-view").onclick = docLink;
  $("#level").onchange = () => { if (state.lsp) state.lsp.setLevel(level()); };
  window.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === "s") { e.preventDefault(); save(); }
    if ((e.ctrlKey || e.metaKey) && e.key === "Enter") { e.preventDefault(); runCommand("run"); }
  });
}

require.config({ paths: { vs: "/static/vendor/vs" } });
require(["vs/editor/editor.main"], async () => {
  state.monaco = window.monaco;
  registerPrpl(monaco);
  registerProviders(monaco);
  if (window.mermaid) mermaid.initialize({ startOnLoad: false, theme: "dark" });
  state.editor = monaco.editor.create($("#editor"), { theme: "prpl-dark", automaticLayout: true, fontSize: 14,
    minimap: { enabled: false }, glyphMargin: true, tabSize: 4, insertSpaces: true, fixedOverflowWidgets: true,
    fontFamily: "JetBrains Mono, Fira Code, ui-monospace, monospace" });
  wire();
  const h = await api("/api/health");
  state.root = h.workspaces;
  const el = $("#prover-status"); el.classList.toggle("off", !h.prover); el.classList.toggle("on", h.prover);
  await loadProjects();
  window.prplReady = true;
});
