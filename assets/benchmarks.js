import { renderKpis, renderBarCharts } from "./benchmark-summary.js";
import { renderTimeline, renderTopologyAndWaterfall } from "./benchmark-trace.js";
import { renderGrepBench } from "./benchmark-grep.js";
import { renderLevenshteinBench } from "./benchmark-levenshtein.js";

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

async function init() {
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
    document.getElementById("otel-meta-header").textContent = missing;
  }
  try {
    renderGrepBench(await loadReport("grep_report.json", "grep-otel-meta"));
  } catch {
    document.getElementById("grep-otel-meta").textContent = "Grep evidence unavailable. Reload to try again.";
  }
  try {
    const lr = await fetch("./benchmarks/levenshtein_report.json");
    if (lr.ok) {
      renderLevenshteinBench(await lr.json());
    }
  } catch (_err) {
    /* optional levenshtein report */
  }
}


init();
