import { renderKpis, renderBarCharts } from "./benchmark-summary.js";
import { renderTimeline, renderTopologyAndWaterfall } from "./benchmark-trace.js";
import { renderGrepBench } from "./benchmark-grep.js";
import { renderLevenshteinBench } from "./benchmark-levenshtein.js";

async function init() {
  const status = document.getElementById("bench-status");
  try {
    const resp = await fetch("./benchmarks/benchmark_report.json");
    if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
    const report = await resp.json();
    if (status) {
      status.textContent = `Loaded real captured report (${report.generated_at_utc}) on ${report.host.platform} | ${report.host.jq_version}`;
    }
    renderKpis(report);
    renderBarCharts(report);
    renderTimeline(report);
    renderTopologyAndWaterfall(report);
  } catch (err) {
    if (status) status.textContent = `Failed to load real benchmark_report.json: ${err}`;
  }
  try {
    const gr = await fetch("./benchmarks/grep_report.json");
    if (gr.ok) {
      renderGrepBench(await gr.json());
    }
  } catch (_err) {
    /* optional grep report */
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
