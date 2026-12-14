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

function clearNode(el) {
  while (el.firstChild) el.removeChild(el.firstChild);
}

const SVG_NS = "http://www.w3.org/2000/svg";

function svgEl(tag, attrs = {}, text = null) {
  const el = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    el.setAttribute(k, String(v));
  }
  if (text !== null) el.textContent = String(text);
  return el;
}

function formatBytes(bytes) {
  const n = Number(bytes || 0);
  if (n >= 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(2)} MB`;
  if (n >= 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${n} B`;
}

function formatDurationNs(ns) {
  const n = Number(ns || 0);
  if (n >= 1e9) return `${(n / 1e9).toFixed(2)} s`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(2)} ms`;
  return `${(n / 1e3).toFixed(1)} us`;
}

function appendTextWithRedacted(parent, text) {
  const str = String(text ?? "");
  const token = "[REDACTED]";
  if (!str.includes(token)) {
    parent.appendChild(document.createTextNode(str));
    return;
  }
  const parts = str.split(token);
  parts.forEach((part, idx) => {
    if (part) parent.appendChild(document.createTextNode(part));
    if (idx < parts.length - 1) {
      const badge = document.createElement("span");
      badge.className = "log-redacted";
      badge.textContent = token;
      parent.appendChild(badge);
    }
  });
}

function parsePinoLogLine(line) {
  const trimmed = line.trim();
  if (!trimmed.startsWith("{") || !trimmed.endsWith("}")) return null;
  let obj;
  try {
    obj = JSON.parse(trimmed);
  } catch (_) {
    return null;
  }
  if (!obj || typeof obj !== "object" || Array.isArray(obj)) return null;
  if (!("level" in obj) || (!("msg" in obj) && !("time" in obj))) return null;
  const rawLvl = obj.level;
  let meta = null;
  if (typeof rawLvl === "number") {
    if (rawLvl <= 10) meta = { label: "TRACE", cls: "trace" };
    else if (rawLvl <= 20) meta = { label: "DEBUG", cls: "debug" };
    else if (rawLvl <= 30) meta = { label: "INFO", cls: "info" };
    else if (rawLvl <= 40) meta = { label: "WARN", cls: "warn" };
    else if (rawLvl >= 60) meta = { label: "FATAL", cls: "error" };
    else meta = { label: "ERROR", cls: "error" };
  } else if (typeof rawLvl === "string") {
    const low = rawLvl.toLowerCase();
    if (low === "trace") meta = { label: "TRACE", cls: "trace" };
    else if (low === "debug") meta = { label: "DEBUG", cls: "debug" };
    else if (low === "info") meta = { label: "INFO", cls: "info" };
    else if (low === "warn" || low === "warning") meta = { label: "WARN", cls: "warn" };
    else if (low === "error") meta = { label: "ERROR", cls: "error" };
    else if (low === "fatal") meta = { label: "FATAL", cls: "error" };
  }
  if (!meta) return null;
  return { obj, meta };
}

function renderPinoLogElement(obj, meta) {
  const row = document.createElement("div");
  row.className = `log-line log-line-${meta.cls}`;

  const badge = document.createElement("span");
  badge.className = `log-badge log-lvl-${meta.cls}`;
  badge.textContent = meta.label;
  row.appendChild(badge);

  if (obj.msg !== undefined) {
    const msgEl = document.createElement("span");
    msgEl.className = "log-msg";
    appendTextWithRedacted(msgEl, String(obj.msg));
    row.appendChild(msgEl);
  }

  const skip = new Set(["level", "time", "msg", "trace_id", "span_id"]);
  for (const [k, v] of Object.entries(obj)) {
    if (skip.has(k)) continue;
    const kv = document.createElement("span");
    kv.className = "log-kv";
    const keyEl = document.createElement("span");
    keyEl.className = "log-k";
    keyEl.textContent = `${k}=`;
    const valEl = document.createElement("span");
    valEl.className = "log-v";
    const valStr = typeof v === "string" ? v : JSON.stringify(v);
    appendTextWithRedacted(valEl, valStr);
    kv.appendChild(keyEl);
    kv.appendChild(valEl);
    row.appendChild(kv);
  }

  if (obj.trace_id || obj.span_id) {
    const traceEl = document.createElement("span");
    traceEl.className = "log-trace";
    const parts = [];
    if (obj.trace_id) parts.push(`trace=${String(obj.trace_id).slice(0, 8)}`);
    if (obj.span_id) parts.push(`span=${String(obj.span_id).slice(0, 8)}`);
    traceEl.textContent = parts.join(" ");
    row.appendChild(traceEl);
  }

  return row;
}

function appendOutput(header, body, cls = "") {
  const out = $("#output");
  clearNode(out);
  const hdr = document.createElement("div");
  hdr.className = "cmd";
  hdr.textContent = header;
  out.appendChild(hdr);

  const pre = document.createElement("div");
  pre.className = cls;
  const text = String(body ?? "");
  const lines = text.split("\n");
  lines.forEach((line, idx) => {
    const pino = parsePinoLogLine(line);
    if (pino) {
      pre.appendChild(renderPinoLogElement(pino.obj, pino.meta));
    } else {
      appendTextWithRedacted(pre, line);
      if (idx < lines.length - 1) {
        pre.appendChild(document.createTextNode("\n"));
      }
    }
  });
  out.appendChild(pre);
}

function classifySpanRole(span) {
  const name = String(span?.name || "span");
  const isError =
    span?.status === "error" ||
    span?.status === "ERROR" ||
    Boolean(span?.error) ||
    /error|fail|fault/i.test(name);
  if (isError) return { role: "error", badge: "FAULT", color: "#ee8f7d" };
  const isRoot =
    !span?.parent_span_id ||
    span.parent_span_id === "0000000000000000" ||
    name === "program";
  if (isRoot) return { role: "root", badge: "ROOT · VM", color: "#f8bb5c" };
  const isStageOrLane =
    /stage|worker|cap|shard|lane|node|rpc|cluster|pipeline/i.test(name) ||
    span?.transport === "tcp" ||
    (span?.node_id && span.node_id !== "vm");
  if (isStageOrLane) return { role: "stage", badge: "STAGE / LANE", color: "#97c4cf" };
  return { role: "span", badge: "@SPAN", color: "#a79bc8" };
}

function truncateLabel(str, maxLen) {
  const s = String(str || "");
  return s.length > maxLen ? `${s.slice(0, maxLen - 1)}…` : s;
}

function buildOtelTopologySvg(list, totalSpanNs, onSelectIndex) {
  const byId = new Map();
  list.forEach((sp, idx) => {
    const sid = String(sp.span_id || `idx-${idx}`);
    byId.set(sid, { span: sp, idx, id: sid, children: [] });
  });

  const roots = [];
  for (const node of byId.values()) {
    const pid = String(node.span.parent_span_id || "");
    if (pid && pid !== "0000000000000000" && pid !== node.id && byId.has(pid)) {
      byId.get(pid).children.push(node);
    } else {
      roots.push(node);
    }
  }
  if (!roots.length && byId.size > 0) {
    roots.push(byId.values().next().value);
  }

  // Assign topological columns (depth) and lanes via BFS with cycle guard
  const columns = new Map();
  const visited = new Set();
  const queue = roots.map((r) => ({ node: r, depth: 0 }));
  while (queue.length > 0) {
    const { node, depth } = queue.shift();
    if (visited.has(node.id)) continue;
    visited.add(node.id);
    node.depth = depth;
    if (!columns.has(depth)) columns.set(depth, []);
    columns.get(depth).push(node);
    for (const child of node.children) {
      if (!visited.has(child.id)) {
        queue.push({ node: child, depth: depth + 1 });
      }
    }
  }
  // Attach any disconnected nodes into depth 1
  for (const node of byId.values()) {
    if (!visited.has(node.id)) {
      node.depth = 1;
      if (!columns.has(1)) columns.set(1, []);
      columns.get(1).push(node);
    }
  }

  const maxDepth = Math.max(0, ...columns.keys());
  const singleNodeSink = list.length === 1;
  const colCount = singleNodeSink ? 2 : maxDepth + 1;
  const maxRows = Math.max(1, ...Array.from(columns.values()).map((arr) => arr.length));

  const nodeW = 172;
  const nodeH = 58;
  const colGap = 52;
  const rowGap = 14;
  const padX = 16;
  const headerH = 26;
  const padY = 12;

  const svgW = Math.max(460, padX * 2 + colCount * nodeW + Math.max(0, colCount - 1) * colGap);
  const svgH = headerH + padY * 2 + maxRows * nodeH + Math.max(0, maxRows - 1) * rowGap;

  const peakRss = Math.max(0, ...list.map((s) => Number(s.rss_bytes || 0)));
  const maxRssScale = Math.max(1, peakRss);

  const svg = svgEl("svg", {
    class: "otel-topo-svg",
    viewBox: `0 0 ${svgW} ${svgH}`,
    role: "img",
    "aria-label": "Cluster thread-lane and OpenTelemetry span topology",
  });

  // Header eyebrow + live memory watermark readout inside SVG
  svg.appendChild(
    svgEl(
      "text",
      {
        x: padX,
        y: 16,
        fill: "#b9babb",
        "font-size": "9.5",
        "letter-spacing": "0.08em",
        "font-weight": "600",
      },
      "CLUSTER / THREAD-LANE & OTEL TOPOLOGY",
    ),
  );
  svg.appendChild(
    svgEl(
      "text",
      {
        x: svgW - padX,
        y: 16,
        fill: "#8caeaf",
        "font-size": "9.5",
        "text-anchor": "end",
      },
      `${list.length} span(s) · peak ${formatBytes(peakRss)} · total ${formatDurationNs(totalSpanNs)}`,
    ),
  );
  svg.appendChild(
    svgEl("line", {
      x1: padX,
      y1: headerH - 2,
      x2: svgW - padX,
      y2: headerH - 2,
      stroke: "#666666",
      "stroke-opacity": "0.45",
      "stroke-width": "1",
    }),
  );

  // Subtle lane rail guides
  for (let r = 0; r < maxRows; r++) {
    const laneY = headerH + padY + r * (nodeH + rowGap) + nodeH / 2;
    svg.appendChild(
      svgEl("line", {
        x1: padX,
        y1: laneY,
        x2: svgW - padX,
        y2: laneY,
        stroke: "#666666",
        "stroke-opacity": "0.2",
        "stroke-dasharray": "3 5",
        "stroke-width": "1",
      }),
    );
  }

  // Position every node
  const positions = new Map();
  for (const [depth, colNodes] of columns.entries()) {
    const colHeight = colNodes.length * nodeH + Math.max(0, colNodes.length - 1) * rowGap;
    const availH = maxRows * nodeH + Math.max(0, maxRows - 1) * rowGap;
    const startY = headerH + padY + (availH - colHeight) / 2;
    colNodes.forEach((node, rowIdx) => {
      const x = padX + depth * (nodeW + colGap);
      const y = startY + rowIdx * (nodeH + rowGap);
      positions.set(node.id, { x, y, cx: x + nodeW / 2, cy: y + nodeH / 2 });
    });
  }

  const edgeGroup = svgEl("g", { class: "otel-topo-edges" });
  const nodeGroup = svgEl("g", { class: "otel-topo-nodes" });

  // Draw parent -> child edges with animated pulse packets
  for (const node of byId.values()) {
    const src = positions.get(node.id);
    if (!src) continue;
    for (const child of node.children) {
      const dst = positions.get(child.id);
      if (!dst) continue;
      const role = classifySpanRole(child.span);
      const x1 = src.x + nodeW;
      const y1 = src.cy;
      const x2 = dst.x;
      const y2 = dst.cy;
      const midX = (x1 + x2) / 2;
      const d = `M ${x1} ${y1} C ${midX} ${y1}, ${midX} ${y2}, ${x2} ${y2}`;

      edgeGroup.appendChild(
        svgEl("path", {
          d,
          fill: "none",
          stroke: "#666666",
          "stroke-width": "1.5",
        }),
      );
      edgeGroup.appendChild(
        svgEl("path", {
          class: "otel-pulse-edge",
          d,
          fill: "none",
          stroke: role.color,
          "stroke-width": "2",
          "stroke-linecap": "round",
        }),
      );
      edgeGroup.appendChild(svgEl("circle", { cx: x1, cy: y1, r: "2.6", fill: "#666666" }));
      edgeGroup.appendChild(svgEl("circle", { cx: x2, cy: y2, r: "3", fill: role.color }));
    }
  }

  // If only 1 span (root program), draw a live pulse link to a Memory Watermark readout card
  if (singleNodeSink) {
    const onlyNode = byId.values().next().value;
    const src = positions.get(onlyNode.id);
    const sinkX = padX + nodeW + colGap;
    const sinkY = src.y;
    const x1 = src.x + nodeW;
    const y1 = src.cy;
    const x2 = sinkX;
    const y2 = sinkY + nodeH / 2;
    const d = `M ${x1} ${y1} L ${x2} ${y2}`;
    edgeGroup.appendChild(
      svgEl("path", { d, fill: "none", stroke: "#666666", "stroke-width": "1.5" }),
    );
    edgeGroup.appendChild(
      svgEl("path", {
        class: "otel-pulse-edge",
        d,
        fill: "none",
        stroke: "#8caeaf",
        "stroke-width": "2",
        "stroke-linecap": "round",
      }),
    );
    edgeGroup.appendChild(svgEl("circle", { cx: x1, cy: y1, r: "2.6", fill: "#f8bb5c" }));
    edgeGroup.appendChild(svgEl("circle", { cx: x2, cy: y2, r: "3", fill: "#8caeaf" }));

    const sinkG = svgEl("g", { transform: `translate(${sinkX}, ${sinkY})` });
    sinkG.appendChild(
      svgEl("rect", {
        x: 0,
        y: 0,
        width: nodeW,
        height: nodeH,
        rx: 6,
        fill: "#303337",
        stroke: "#666666",
        "stroke-dasharray": "4 3",
      }),
    );
    sinkG.appendChild(
      svgEl("text", { x: 10, y: 15, fill: "#8caeaf", "font-size": "8.5", "font-weight": "600" }, "WATERMARK · REGION"),
    );
    sinkG.appendChild(
      svgEl("text", { x: 10, y: 33, fill: "#f3f5f6", "font-size": "11", "font-weight": "600" }, `Peak ${formatBytes(peakRss)}`),
    );
    sinkG.appendChild(
      svgEl("text", { x: 10, y: 49, fill: "#b9babb", "font-size": "9.5" }, "Add @span or @stage for lanes"),
    );
    nodeGroup.appendChild(sinkG);
  }

  // Draw interactive span cards
  const topoNodes = [];
  for (const node of byId.values()) {
    const pos = positions.get(node.id);
    if (!pos) continue;
    const sp = node.span;
    const role = classifySpanRole(sp);
    const g = svgEl("g", {
      class: node.idx === 0 ? "otel-topo-node selected" : "otel-topo-node",
      transform: `translate(${pos.x}, ${pos.y})`,
      "data-span-idx": node.idx,
    });
    const fullName = String(sp.name || "span");
    g.appendChild(
      svgEl(
        "title",
        {},
        `${fullName} (${role.badge}) — ${formatDurationNs(sp.duration_ns)} | ${formatBytes(sp.rss_bytes)}`,
      ),
    );
    g.appendChild(
      svgEl("rect", {
        class: "otel-node-box",
        x: 0,
        y: 0,
        width: nodeW,
        height: nodeH,
        rx: 6,
        fill: "#333333",
        stroke: "#666666",
        "stroke-width": "1",
      }),
    );
    // Role accent stripe on left edge
    g.appendChild(
      svgEl("rect", {
        x: 0,
        y: 0,
        width: 4,
        height: nodeH,
        rx: 2,
        fill: role.color,
      }),
    );
    const shortId = String(sp.span_id || "").slice(0, 6);
    g.appendChild(
      svgEl(
        "text",
        { x: 12, y: 15, fill: role.color, "font-size": "8.5", "font-weight": "600" },
        shortId ? `${role.badge} · ${shortId}` : role.badge,
      ),
    );
    g.appendChild(
      svgEl(
        "text",
        { x: 12, y: 31, fill: "#f3f5f6", "font-size": "11", "font-weight": "600" },
        truncateLabel(fullName, 20),
      ),
    );
    g.appendChild(
      svgEl(
        "text",
        { x: 12, y: 45, fill: "#b9babb", "font-size": "9.2" },
        `${formatDurationNs(sp.duration_ns)} · ${formatBytes(sp.rss_bytes)}`,
      ),
    );
    // Tiny inline memory watermark gauge
    const barW = nodeW - 22;
    const fillW = Math.max(4, Math.round((Number(sp.rss_bytes || 0) / maxRssScale) * barW));
    g.appendChild(
      svgEl("rect", { x: 12, y: 50, width: barW, height: 3, rx: 1.5, fill: "#242424" }),
    );
    g.appendChild(
      svgEl("rect", { x: 12, y: 50, width: fillW, height: 3, rx: 1.5, fill: "#8caeaf" }),
    );

    g.onclick = () => onSelectIndex(node.idx);
    nodeGroup.appendChild(g);
    topoNodes.push(g);
  }

  svg.appendChild(edgeGroup);
  svg.appendChild(nodeGroup);
  return { svg, topoNodes };
}

function renderOtelSpans(spans) {
  const box = $("#otel-view");
  const badge = $("#otel-count");
  const list = Array.isArray(spans) ? spans : [];
  if (badge) badge.textContent = String(list.length);
  if (!box) return;
  clearNode(box);
  if (!list.length) {
    box.textContent = "No OpenTelemetry spans captured for this run.";
    return;
  }
  const traceId = list[0].trace_id || "local";
  const minStart = Math.min(...list.map((s) => Number(s.start_time_unix_nano || 0)));
  const maxEnd = Math.max(
    ...list.map((s) => Number(s.end_time_unix_nano || s.start_time_unix_nano || 0)),
  );
  const totalSpanNs = Math.max(1, maxEnd - minStart);
  const peakRss = Math.max(0, ...list.map((s) => Number(s.rss_bytes || 0)));

  const meta = document.createElement("div");
  meta.className = "otel-meta";
  meta.textContent = `trace_id=${traceId} | ${list.length} span(s) | peak ${formatBytes(peakRss)} | total ${(totalSpanNs / 1e6).toFixed(3)} ms`;
  box.appendChild(meta);

  const inspector = document.createElement("pre");
  inspector.className = "otel-inspector";
  const rowEls = [];
  let topoNodes = [];

  const selectSpan = (idx) => {
    const sp = list[idx];
    if (!sp) return;
    rowEls.forEach((el, i) => el.classList.toggle("selected", i === idx));
    topoNodes.forEach((el) =>
      el.classList.toggle("selected", Number(el.getAttribute("data-span-idx")) === idx),
    );
    inspector.textContent = JSON.stringify(sp, null, 2);
  };

  // Live Cluster / Thread-Lane & OTel Topology SVG Visualizer above waterfall list
  const topoWrap = document.createElement("div");
  topoWrap.className = "otel-topo-wrap";
  const built = buildOtelTopologySvg(list, totalSpanNs, selectSpan);
  topoNodes = built.topoNodes;
  topoWrap.appendChild(built.svg);
  box.appendChild(topoWrap);

  list.forEach((s, idx) => {
    const role = classifySpanRole(s);
    const row = document.createElement("div");
    row.className = idx === 0 ? "otel-row selected" : "otel-row";

    const nameEl = document.createElement("span");
    nameEl.textContent = String(s.name || "span");
    row.appendChild(nameEl);

    const track = document.createElement("div");
    track.className = "otel-bar-track";
    const fill = document.createElement("div");
    fill.className = `otel-bar-fill role-${role.role}`;
    const startPct = ((Number(s.start_time_unix_nano || minStart) - minStart) / totalSpanNs) * 100;
    const widthPct = Math.max(2, (Number(s.duration_ns || 0) / totalSpanNs) * 100);
    fill.style.left = `${Math.min(98, Math.max(0, startPct)).toFixed(2)}%`;
    fill.style.width = `${Math.min(100 - startPct, widthPct).toFixed(2)}%`;
    track.appendChild(fill);
    row.appendChild(track);

    const durEl = document.createElement("span");
    durEl.textContent = `${(Number(s.duration_ns || 0) / 1e3).toFixed(1)} us`;
    row.appendChild(durEl);

    const rssEl = document.createElement("span");
    rssEl.textContent = `${Number(s.rss_bytes || 0)} B`;
    row.appendChild(rssEl);

    row.onclick = () => selectSpan(idx);
    rowEls.push(row);
    box.appendChild(row);
  });
  selectSpan(0);
  box.appendChild(inspector);
}

function isTestSnippet(snippet) {
  return /(?:^|\n)\s*test\s+"/.test(snippet);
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
      state.pendingChanges.get(model)?.();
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
  clearNode(ul);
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
    const codeEl = document.createElement("b");
    codeEl.textContent = String(d.code || "ERR");
    const msgEl = document.createElement("span");
    msgEl.textContent = `line ${line}: ${String(d.message || "")}`;
    li.appendChild(codeEl);
    li.appendChild(msgEl);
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
    li.onclick = () => openFile(name);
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
    renderOutline();
  }
  model.onWillDispose(() => {
    clearTimeout(timer);
    state.pendingChanges.delete(model);
  });
  model.onDidChangeContent(() => {
    const text = model.getValue();
    state.files[name] = text;
    if (name.endsWith(".prpl") && state.lsp) {
      clearTimeout(timer);
      state.pendingChanges.set(model, flush);
      timer = setTimeout(flush, 120);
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

function loadProject(projId) {
  const proj = state.projects.find((p) => p.id === projId) || state.projects[0];
  if (!proj) return;
  state.currentProject = proj;
  const sel = $("#project");
  if (sel && sel.value !== proj.id) sel.value = proj.id;
  renderProjectList();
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
  if (!state.nativeApi && proj.default_engine === "wasm_jit") {
    $("#engine").value = "jit";
    setPill("#wasm-status", "WASM-JIT Active", "jit");
  } else if (!state.nativeApi) {
    $("#engine").value = "vm";
    setPill("#wasm-status", "Rust WASM Ready", "on");
  }
  updateCompilerOptions();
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
        const cleanStderr = String(res.stderr || "")
          .split("\n")
          .filter((ln) => !(ln.trim().startsWith('{"trace_id":') && ln.trim().endsWith("}")))
          .join("\n")
          .trim();
        const body = [res.stdout, cleanStderr].filter(Boolean).join("\n");
        const hdr = `$ prpl run --vm --level ${level} ${state.activeFile}  [native Docker | ${elapsedMs} ms | exit ${res.exit_code}]`;
        appendOutput(hdr, body || "(no output)", res.exit_code === 0 ? "" : "err");
        showPanel("output");
        return;
      }
      if (cmd === "check") {
        const res = await postNativeApi("/api/check", basePayload);
        const cleanStderr = String(res.stderr || "")
          .split("\n")
          .filter((ln) => !(ln.trim().startsWith('{"trace_id":') && ln.trim().endsWith("}")))
          .join("\n")
          .trim();
        const body = [res.stdout, cleanStderr].filter(Boolean).join("\n");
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
        const cleanStderr = String(res.stderr || "")
          .split("\n")
          .filter((ln) => !(ln.trim().startsWith('{"trace_id":') && ln.trim().endsWith("}")))
          .join("\n")
          .trim();
        const body = [res.stdout, cleanStderr].filter(Boolean).join("\n");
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
        const cleanStderr = String(res.stderr || "")
          .split("\n")
          .filter((ln) => !(ln.trim().startsWith('{"trace_id":') && ln.trim().endsWith("}")))
          .join("\n")
          .trim();
        const body = [res.stdout, cleanStderr].filter(Boolean).join("\n");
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
          options: { fileName: state.activeFile, level, files: state.files, treeShake: $("#tree-shake").checked, optimize: $("#optimize").checked },
        });
        $("#wat-view").textContent =
          res.wat || res.stderr || "No WAT generated (check compilation error in Output).";
        const cleanStderr = String(res.stderr || "")
          .split("\n")
          .filter((ln) => !(ln.trim().startsWith('{"trace_id":') && ln.trim().endsWith("}")))
          .join("\n")
          .trim();
        const body = [res.stdout, cleanStderr].filter(Boolean).join("\n");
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
            treeShake: $("#tree-shake").checked,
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
        const cleanStderr = String(res.stderr || "")
          .split("\n")
          .filter((ln) => !(ln.trim().startsWith('{"trace_id":') && ln.trim().endsWith("}")))
          .join("\n")
          .trim();
        const body = [res.stdout, cleanStderr].filter(Boolean).join("\n");
        const hdr = `$ prpl run --vm --level ${level} ${state.activeFile}  [${res.steps} steps | ${res.peak_bytes} B peak | ${res.elapsedMs} ms | exit ${res.exit_code}]`;
        renderOtelSpans(res.otel_spans || []);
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
      runCommand(isTestSnippet(snippet) ? "test" : "run");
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
      state.files["scratch.prpl"] = snippet;
      const existing = state.models.get(fileUri("scratch.prpl"));
      if (existing) existing.setValue(snippet);
      openFile("scratch.prpl");
      runCommand(isTestSnippet(snippet) ? "test" : "run");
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
        const url = `${window.location.origin}${window.location.pathname}#code=${b64}`;
        window.history.replaceState(null, "", `#code=${b64}`);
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
    loadProject(state.projects[0].id);
    applyUrlHash();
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
