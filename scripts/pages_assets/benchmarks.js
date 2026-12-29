import { renderKpis, renderBarCharts } from "./benchmark-summary.js";
import { renderTimeline, renderTopologyAndWaterfall } from "./benchmark-trace.js";
import { renderGrepBench } from "./benchmark-grep.js";
import { renderLevenshteinBench } from "./benchmark-levenshtein.js";
import { observeVisibility } from "./benchmark-chart.js";

async function loadReport(filename, id) {
  const response = await fetch("./benchmarks/" + filename);
  if (!response.ok) throw new Error("Missing capture");
  const bytes = await response.arrayBuffer();
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  const identity = [...digest].map(n => n.toString(16).padStart(2, "0")).join("");
  if (identity !== document.getElementById(id).dataset.report) throw new Error("Unreviewed capture");
  // Keep the full nanosecond timestamps through JSON parsing. Only relative offsets fit in Number.
  const raw = new TextDecoder().decode(bytes);
  return JSON.parse(raw.replace(/("(?:start|end)_time_unix_nano":\s*)(\d+)/g, '$1"$2"'));
}

function pauseStreamAnimations() {
  const levBtn = document.getElementById("lev-play");
  if (levBtn && levBtn.textContent === "Pause") levBtn.click();
  const tlBtn = document.getElementById("timeline-play");
  if (tlBtn && tlBtn.textContent === "Pause") tlBtn.click();
}

let streamsLoaded = false;
let streamsLoading = false;

async function loadStreamsDossier() {
  if (streamsLoaded || streamsLoading) return;
  streamsLoading = true;
  const status = document.getElementById("bench-status");
  try {
    const report = await loadReport("benchmark_report.json", "chart-topology");
    if (status) {
      status.textContent = `Loaded real captured report (${report.generated_at_utc}) on ${report.host.platform} | ${report.host.jq_version}`;
    }
    renderKpis(report);
    renderBarCharts(report);
    renderTimeline(report);
    renderTopologyAndWaterfall(report);
  } catch {
    const missing = "Scan evidence unavailable. Reload to try again.";
    if (status) status.textContent = missing;
    const meta = document.getElementById("otel-meta-header");
    if (meta) meta.textContent = missing;
  }
  try {
    renderGrepBench(await loadReport("grep_report.json", "grep-otel-meta"));
  } catch {
    const grepMeta = document.getElementById("grep-otel-meta");
    if (grepMeta) grepMeta.textContent = "Grep evidence unavailable. Reload to try again.";
  }
  try {
    const lr = await fetch("./benchmarks/levenshtein_report.json");
    if (lr.ok) {
      renderLevenshteinBench(await lr.json());
    }
  } catch (_err) {
    /* optional levenshtein report */
  }
  streamsLoaded = true;
  streamsLoading = false;
}

function initLazyStreams() {
  const dossier = document.getElementById("dossier-streams");
  if (!dossier) {
    const anchor = document.getElementById("bench-status");
    observeVisibility(anchor, loadStreamsDossier, pauseStreamAnimations);
    return;
  }
  if (dossier.open) loadStreamsDossier();
  dossier.addEventListener("toggle", () => {
    if (dossier.open) loadStreamsDossier();
    else pauseStreamAnimations();
  });
  observeVisibility(dossier, () => {
    if (dossier.open) loadStreamsDossier();
  }, pauseStreamAnimations);
}

initLazyStreams();
