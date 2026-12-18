import { messages } from "./messages.js";

export function clearNode(el) {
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

const levels = new Map([
  ["trace", {label: "TRACE", cls: "trace"}],
  ["debug", {label: "DEBUG", cls: "debug"}],
  ["info", {label: "INFO", cls: "info"}],
  ["warn", {label: "WARN", cls: "warn"}],
  ["error", {label: "ERROR", cls: "error"}],
  ["fatal", {label: "FATAL", cls: "error"}],
]);

function pinoLevel(value) {
  if (typeof value === "number") {
    if (value <= 10) return levels.get("trace");
    if (value <= 20) return levels.get("debug");
    if (value <= 30) return levels.get("info");
    if (value <= 40) return levels.get("warn");
    return levels.get(value >= 60 ? "fatal" : "error");
  }
  if (typeof value !== "string") return null;
  const name = value.toLowerCase();
  return levels.get(name === "warning" ? "warn" : name);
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
  const meta = pinoLevel(obj.level);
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

export function appendOutput(header, body, cls = "") {
  const out = document.querySelector("#output");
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

function indexSpanTree(list) {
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
  return {byId, roots};
}

function spanColumns(byId, roots) {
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
  return columns;
}

function drawSpanEdges(byId, positions, edgeGroup, nodeW) {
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
}

function buildOtelTopologySvg(list, totalSpanNs, onSelectIndex) {
  const {byId, roots} = indexSpanTree(list);
  const columns = spanColumns(byId, roots);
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

  drawSpanEdges(byId, positions, edgeGroup, nodeW);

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

export function renderOtelSpans(spans) {
  const box = document.querySelector("#otel-view");
  const badge = document.querySelector("#otel-count");
  const list = Array.isArray(spans) ? spans : [];
  if (badge) badge.textContent = String(list.length);
  if (!box) return;
  clearNode(box);
  if (!list.length) {
    box.textContent = messages.noSpans;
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
