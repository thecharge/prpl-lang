export const SVG_NS = "http://www.w3.org/2000/svg";

// sndv.xyz brand tokens & canonical chart series order:
// accent, ink, sage, clay, violet, red, blue
export const T = {
  paper: "#242424",
  bg: "#2b2b2b",
  surface: "#333333",
  panel: "#303337",
  raised: "#3d3d3d",
  line: "#666666",
  ink: "#f3f5f6",
  muted: "#d3d6d5",
  dim: "#b9babb",
  accent: "#f8bb5c",
  accentFg: "#2b2b2b",
  blue: "#97c4cf",
  sage: "#8caeaf",
  clay: "#cf8e72",
  violet: "#a79bc8",
  red: "#ee8f7d",
  accentTint: "#3e392e",
  redTint: "#46332f",
};

export const SERIES = [
  T.accent, // 0: focus / primary PRPL local
  T.ink,    // 1: baseline / reference
  T.sage,   // 2: growth / distributed PRPL
  T.clay,   // 3: secondary baseline
  T.violet, // 4: auxiliary
  T.red,    // 5: failure / OOM
  T.blue,   // 6: signal / trace
];

export const MONO = '"JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace';
export const SANS = '"Inter Variable", "Inter", system-ui, sans-serif';

export function svgEl(tag, attrs = {}, text = null) {
  const el = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    el.setAttribute(k, String(v));
  }
  if (text !== null) el.textContent = String(text);
  return el;
}

export function clear(el) {
  while (el.firstChild) el.removeChild(el.firstChild);
}

export function fmtMb(bytes) {
  return `${(Number(bytes) / (1024 * 1024)).toFixed(2)} MB`;
}

export function runColor(run) {
  if (run.oom_killed) return SERIES[5]; // red (failure)
  if (run.id === "prpl_local_14m") return SERIES[0]; // accent (focus)
  if (run.id === "prpl_distributed_2c_14m") return SERIES[2]; // sage (growth)
  if (run.id === "jq_ndjson") return SERIES[1]; // ink
  if (run.id === "jq_stream") return SERIES[3]; // clay
  return run.engine === "prpl" ? SERIES[0] : SERIES[4];
}

export function makeKpiCard(labelText, valueText, subText, tone) {
  const box = document.createElement("div");
  box.className = tone ? `kpi-card kpi-${tone}` : "kpi-card";
  const lbl = document.createElement("div");
  lbl.className = "kpi-label";
  lbl.textContent = labelText;
  const val = document.createElement("div");
  val.className = "kpi-value";
  val.textContent = valueText;
  const sub = document.createElement("div");
  sub.className = "kpi-sub";
  sub.textContent = subText;
  box.append(lbl, val, sub);
  return box;
}

export function observeVisibility(el, onVisible, onHidden) {
  if (!el) return () => {};
  if (typeof IntersectionObserver === "undefined") {
    onVisible();
    return () => {};
  }
  const obs = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (entry.isIntersecting) onVisible();
      else if (onHidden) onHidden();
    }
  }, { rootMargin: "120px 0px", threshold: 0.01 });
  obs.observe(el);
  return () => obs.disconnect();
}
